//! `auto_update` in termwall.toml: off (the default: GitHub is asked only when somebody runs
//! `termwall update` or `termwall version`), notify (asked once a day, the page's status line says
//! when a version is out) or on (and the installer's copy updates itself the way `termwall update`
//! does).
//!
//! What "on" trusts: the GitHub account the releases come from. The checksum is GitHub's own for
//! the same file, so it finds a broken download, not a hijacked account.
//!
//! A thread of the server looks once a minute whether something is due. What it asked and tried is
//! kept in update.json next to token.js, so a restart doesn't ask again; a failure is written
//! down there too and waits for its next day like everything else. Nothing is ever shown for one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::integrate::{self, Installer, VERSION, version_tuple};
use crate::paths::Paths;
use crate::style;
use crate::util::{self, Value};

const DAY: f64 = 86_400.0;
/// The network and the desktop have other things to do right after a logon.
const SETTLE: Duration = Duration::from_secs(120);
/// A version that didn't install three times waits for somebody to look.
const TRIES: u64 = 3;
/// Only this repository's release files are ever started.
const DOWNLOADS: &str = "https://github.com/PantoYT/termwall/releases/download/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Notify,
    On,
}

/// The mode in termwall.toml's main table. A switcher's theme.json has no say.
pub fn mode(style_file: &Path) -> Mode {
    let own = style::load_config(style_file).0;
    match own.as_ref().and_then(|o| o.get("auto_update")).and_then(Value::as_str) {
        Some("notify") => Mode::Notify,
        Some("on") => Mode::On,
        _ => Mode::Off,
    }
}

/// update.json: when GitHub was asked, what it said, and what was tried.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub checked: f64,
    /// the newest version GitHub named, "" when that is this one
    pub latest: String,
    pub asset: Option<Installer>,
    pub tries: u64,
    pub tried: f64,
}

impl State {
    pub fn read(file: &Path) -> State {
        let v = util::read_json(file).unwrap_or_default();
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        let num = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        State {
            checked: num("checked"),
            latest: text("latest").unwrap_or_default(),
            asset: text("name").map(|name| Installer {
                name,
                url: text("url"),
                size: v.get("size").and_then(Value::as_u64),
                sha256: text("sha256"),
            }),
            tries: num("tries") as u64,
            tried: num("tried"),
        }
    }

    fn write(&self, file: &Path) {
        let a = self.asset.as_ref();
        let v = serde_json::json!({
            "checked": self.checked, "latest": self.latest, "tries": self.tries, "tried": self.tried,
            "name": a.map(|a| &a.name), "url": a.and_then(|a| a.url.as_ref()), "size": a.and_then(|a| a.size),
            "sha256": a.and_then(|a| a.sha256.as_ref()),
        });
        let text = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
        let _ = util::write_in_place(file, &util::native_newlines(&text));
    }

    /// The version that is out, when it is newer than this one.
    pub fn newer(&self) -> Option<&str> {
        (version_tuple(&self.latest) > version_tuple(VERSION)).then_some(self.latest.as_str())
    }

    /// GitHub's answer. Another version than last time starts its tries over.
    fn answer(&mut self, release: Option<&Value>) {
        let tag = release.and_then(|r| r.get("tag_name")).and_then(Value::as_str).unwrap_or("").trim_start_matches('v');
        if tag != self.latest {
            (self.tries, self.tried) = (0, 0.0);
        }
        self.latest = tag.to_string();
        self.asset = release.and_then(integrate::pick_installer);
    }
}

pub fn state_file(paths: &Paths) -> PathBuf {
    paths.data_dir.join("update.json")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Ask,
    Install,
}

/// What is due now. `ours`: the installer's copy, the only kind that updates itself (a clone is
/// git's, a package is its manager's). `busy`: a fullscreen app, a game, a presentation.
pub fn due(mode: Mode, st: &State, now: f64, ours: bool, busy: bool) -> Step {
    // a clock set back must not stop the checks for years
    let old = |t: f64| now - t >= DAY || t > now + 60.0;
    if mode == Mode::Off {
        Step::Nothing
    } else if old(st.checked) {
        Step::Ask
    } else if mode == Mode::On && ours && !busy && st.newer().is_some() && st.tries < TRIES && old(st.tried) && installable(st) {
        Step::Install
    } else {
        Step::Nothing
    }
}

/// A file of this repository with a checksum to hold it against.
fn installable(st: &State) -> bool {
    st.asset.as_ref().is_some_and(|a| a.sha256.is_some() && a.url.as_ref().is_some_and(|u| u.starts_with(DOWNLOADS)))
}

/// Is a fullscreen app, a game or a presentation on screen? Windows' own answer to "may I
/// interrupt now".
fn busy() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{
            QUNS_APP, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
        };
        let mut s = 0;
        // SAFETY: s receives the state.
        let ok = unsafe { SHQueryUserNotificationState(&mut s) } >= 0;
        ok && [QUNS_APP, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&s)
    }
    #[cfg(not(windows))]
    false
}

/// What the page is told: the version that is out, unless it is about to install itself.
static SHOWN: Mutex<Option<String>> = Mutex::new(None);

pub fn available() -> Option<String> {
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn shown(mode: Mode, st: &State, ours: bool) -> Option<String> {
    let by_itself = mode == Mode::On && ours && st.tries < TRIES && installable(st);
    st.newer().filter(|_| mode != Mode::Off && !by_itself).map(String::from)
}

/// The thread behind it, for as long as the server runs.
pub fn start(paths: Arc<Paths>) {
    let _ = std::thread::Builder::new().name("termwall-updates".into()).spawn(move || {
        let began = Instant::now();
        let file = state_file(&paths);
        let ours = cfg!(windows) && !paths.system_install && integrate::install_kind(&paths.app_dir) == "installer";
        loop {
            let mode = mode(&paths.style_file);
            let mut st = if mode == Mode::Off { State::default() } else { State::read(&file) };
            *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = shown(mode, &st, ours);
            if began.elapsed() >= SETTLE {
                let now = util::now_secs();
                match due(mode, &st, now, ours, busy()) {
                    Step::Nothing => {}
                    Step::Ask => {
                        // written first: whatever happens next, it is asked once today
                        st.checked = now;
                        st.write(&file);
                        if let Ok(rel) = integrate::newer_release(10) {
                            st.answer(rel.as_ref());
                            st.write(&file);
                        }
                        continue;
                    }
                    Step::Install => {
                        (st.tries, st.tried) = (st.tries + 1, now);
                        st.write(&file);
                        if let Some(a) = &st.asset {
                            // the installer closes this server and starts the new one
                            let _ = integrate::download_and_install(a, &|_| {});
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(if began.elapsed() < SETTLE { 10 } else { 60 }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 2_000_000_000.0;

    fn out(checked: f64) -> State {
        let mut st = State { checked, ..State::default() };
        st.answer(Some(&serde_json::json!({"tag_name": "v999.0.0", "assets": [{
            "name": "termwall-setup-999.0.0.exe", "size": 5, "digest": "sha256:ab",
            "browser_download_url": format!("{DOWNLOADS}v999.0.0/termwall-setup-999.0.0.exe"),
        }]})));
        st
    }

    #[test]
    fn asks_once_a_day_and_never_when_off() {
        let never = State::default();
        assert_eq!(due(Mode::Off, &never, NOW, true, false), Step::Nothing);
        assert_eq!(due(Mode::Notify, &never, NOW, true, true), Step::Ask, "asking disturbs nobody");
        for m in [Mode::Notify, Mode::On] {
            let asked = State { checked: NOW - 3600.0, ..State::default() };
            assert_eq!(due(m, &asked, NOW, true, false), Step::Nothing, "asked today, answered or not");
            assert_eq!(due(m, &asked, NOW + DAY, true, false), Step::Ask);
            let future = State { checked: NOW + 10.0 * DAY, ..State::default() };
            assert_eq!(due(m, &future, NOW, true, false), Step::Ask, "the clock was set back");
        }
    }

    #[test]
    fn installs_only_the_installers_copy_and_not_over_a_game() {
        let st = out(NOW - 60.0);
        assert_eq!(st.newer(), Some("999.0.0"));
        assert_eq!(due(Mode::On, &st, NOW, true, false), Step::Install);
        assert_eq!(due(Mode::On, &st, NOW, true, true), Step::Nothing, "a fullscreen app");
        assert_eq!(due(Mode::On, &st, NOW, false, false), Step::Nothing, "a clone or a package");
        assert_eq!(due(Mode::Notify, &st, NOW, true, false), Step::Nothing);
        let failed = State { tries: 1, tried: NOW - 3600.0, ..st.clone() };
        assert_eq!(due(Mode::On, &failed, NOW, true, false), Step::Nothing, "once a day");
        let gave_up = State { tries: TRIES, tried: NOW - 5.0 * DAY, ..st.clone() };
        assert_eq!(due(Mode::On, &gave_up, NOW, true, false), Step::Nothing);

        // what the page says: nothing while it will install itself, otherwise the version
        assert_eq!(shown(Mode::On, &st, true), None);
        assert_eq!(shown(Mode::On, &gave_up, true).as_deref(), Some("999.0.0"));
        assert_eq!(shown(Mode::On, &st, false).as_deref(), Some("999.0.0"));
        assert_eq!(shown(Mode::Notify, &st, true).as_deref(), Some("999.0.0"));
        assert_eq!(shown(Mode::Off, &st, true), None);

        // a file from elsewhere, or with nothing to check it against, is never started
        for change in [("url", "https://example.com/x.exe"), ("sha256", "")] {
            let mut odd = st.clone();
            let a = odd.asset.as_mut().unwrap();
            if change.0 == "url" {
                a.url = Some(change.1.into())
            } else {
                a.sha256 = None
            }
            assert_eq!(due(Mode::On, &odd, NOW, true, false), Step::Nothing);
        }
    }

    #[test]
    fn the_state_file_and_a_newer_version() {
        let td = util::TempDir::new().expect("temp dir");
        let f = td.join("update.json");
        assert_eq!(State::read(&f), State::default());
        let mut st = State { tries: 2, tried: 5.0, ..out(7.0) };
        st.write(&f);
        assert_eq!(State::read(&f), st);
        st.answer(Some(&serde_json::json!({"tag_name": "v999.0.1"})));
        assert_eq!((st.tries, st.tried, st.asset.is_none()), (0, 0.0, true), "the next version gets its own tries");
        st.answer(None);
        assert_eq!(st.newer(), None);
        std::fs::write(&f, "not json").unwrap();
        assert_eq!(State::read(&f), State::default());
    }

    #[test]
    fn only_termwall_toml_switches_it_on() {
        let td = util::TempDir::new().expect("temp dir");
        let (sf, tf) = (td.join("termwall.toml"), td.join("theme.json"));
        std::fs::write(&tf, r#"{"style": {"auto_update": "on", "layout": "board"}}"#).unwrap();
        std::fs::write(&sf, "[screen.2]\nauto_update = \"on\"\n").unwrap();
        assert_eq!(mode(&sf), Mode::Off);
        assert_eq!(style::read_style(&sf, &tf, Some("2"))["auto_update"], "off", "neither a switcher nor a screen");
        assert!(style::check_config(&sf).iter().any(|p| p.contains("auto_update")), "and termwall check says so");
        assert!(style::write_value(&sf, Some("2"), "auto_update", Some(Value::from("on"))).is_err());
        style::set_style("auto_update", "notify", &sf).expect("--style");
        assert_eq!(mode(&sf), Mode::Notify);
        assert!(style::set_style("auto_update", "sometimes", &sf).is_err());
    }
}
