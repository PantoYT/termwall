//! Starting at logon (Windows): a per-user Task Scheduler task with a logon trigger, and an entry
//! under HKCU Run where the task can't be registered.
//!
//! Why the task: Windows works through the Run entries one after another, and on a PC with many
//! of them the last ones start more than a minute after the desktop. A logon task starts with it.
//!
//! What a non-administrator may register (MS-TSCH 3.2.5.1.1): a task running as themselves, with
//! a logon trigger that names themselves. So both name the user's SID; `schtasks /sc onlogon`,
//! whose trigger names nobody, is refused. Task names are shared by every user of the PC, so the
//! SID is in the name too.
//!
//! One rule holds everywhere here: never both the task and the Run entry switched on, and a start
//! somebody switched off (in Task Scheduler, or the Run entry in Task Manager) stays off.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Task,
    Run,
}

/// One way termwall is started at logon.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub command: String,
    pub enabled: bool,
}

impl Entry {
    /// "scheduled task" / "Run entry", for people.
    pub fn how(&self) -> &'static str {
        match self.kind {
            Kind::Task => "scheduled task",
            Kind::Run => "Run entry",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Server,
    Host,
}

/// Where one of them is kept: the task's name and the value under HKCU Run.
#[derive(Clone, Debug)]
pub struct Place {
    pub task: String,
    pub value: String,
    pub about: &'static str,
}

/// The entry that starts it, if one is switched on.
pub fn active(entries: &[Entry]) -> Option<&Entry> {
    entries.iter().find(|e| e.enabled)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Register the task (the Run entry goes), switched on or off.
    Register {
        enabled: bool,
    },
    Leave,
}

/// What an install or update does with what it finds. `first`: nothing was installed before, and
/// this one should start at logon.
pub fn plan(first: bool, entries: &[Entry]) -> Plan {
    let of = |k: Kind| entries.iter().find(|e| e.kind == k);
    match (of(Kind::Task), of(Kind::Run)) {
        // a task is written again (the path, this version's settings) and keeps its switch; a Run
        // entry next to it would start termwall twice, so the two become one
        (Some(t), r) => Plan::Register { enabled: t.enabled || r.is_some_and(|r| r.enabled) },
        // before 3.1.1 it was the Run entry
        (None, Some(r)) if r.enabled => Plan::Register { enabled: true },
        // switched off in Task Manager: left as it is, where it can be switched on again
        (None, Some(_)) => Plan::Leave,
        // removed by hand, or never there
        (None, None) if first => Plan::Register { enabled: true },
        (None, None) => Plan::Leave,
    }
}

fn xml_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The task: at this user's logon, as this user, with their ordinary rights. The scheduler's
/// defaults would stop it after three days and on battery, and run it at a lowered priority.
pub fn task_xml(sid: &str, about: &str, exe: &Path, args: &str, enabled: bool) -> String {
    let args = if args.is_empty() { String::new() } else { format!("<Arguments>{}</Arguments>", xml_text(args)) };
    let dir = exe.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Author>termwall</Author><Description>{about}</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{sid}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
    <Enabled>{enabled}</Enabled>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command>{args}<WorkingDirectory>{}</WorkingDirectory></Exec></Actions>
</Task>"#,
        xml_text(&exe.to_string_lossy()),
        xml_text(&dir),
        about = xml_text(about),
    )
}

#[cfg(windows)]
pub use windows_impl::*;

#[cfg(windows)]
mod windows_impl {
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::VARIANT_BOOL;
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::System::TaskScheduler::{
        IExecAction, ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::{BSTR, Interface};

    use super::{Entry, Kind, Place, Plan, What, active, plan, task_xml};
    use crate::platform::reg;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where Task Manager and Settings keep what was switched off there: 12 bytes, odd first byte = off.
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const NOT_FOUND: u32 = 0x8007_0002;

    pub fn place(what: What) -> Place {
        let sid = crate::platform::user_sid().unwrap_or_default();
        let (name, value, about) = match what {
            What::Server => ("server", "termwall", "termwall's stats server, at logon"),
            What::Host => ("host", "termwall-host", "termwall on the desktop (termwall host), at logon"),
        };
        Place { task: format!("termwall-{name}-{sid}"), value: value.into(), about }
    }

    /// Run something with the Task Scheduler's root folder, on a thread of its own (COM).
    fn scheduler<T: Send>(f: impl FnOnce(&ITaskFolder) -> windows::core::Result<T> + Send) -> Result<T, windows::core::Error> {
        std::thread::scope(|s| {
            s.spawn(|| {
                // SAFETY: COM for this thread only; the interfaces never leave it.
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let svc: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_ALL)?;
                    let none = VARIANT::default();
                    svc.Connect(&none, &none, &none, &none)?;
                    f(&svc.GetFolder(&BSTR::from("\\"))?)
                }
            })
            .join()
            .unwrap_or_else(|_| Err(windows::core::Error::empty()))
        })
    }

    fn task_entry(name: &str) -> Option<Entry> {
        scheduler(|root| {
            // SAFETY: calls on this thread's own interfaces.
            unsafe {
                let t = root.GetTask(&BSTR::from(name))?;
                let exec: IExecAction = t.Definition()?.Actions()?.get_Item(1)?.cast()?;
                let (mut path, mut args) = (BSTR::new(), BSTR::new());
                exec.Path(&mut path)?;
                exec.Arguments(&mut args)?;
                let path = path.to_string();
                let command = format!("\"{}\" {args}", path.trim_matches('"')).trim_end().to_string();
                Ok(Entry { kind: Kind::Task, command, enabled: t.Enabled()?.as_bool() })
            }
        })
        .ok()
    }

    fn run_entry(value: &str) -> Option<Entry> {
        let command = reg::read(reg::HKCU, RUN, value).filter(|s| !s.is_empty())?;
        let off = reg::read_bytes(reg::HKCU, APPROVED, value).and_then(|b| b.first().copied()).is_some_and(|b| b & 1 == 1);
        Some(Entry { kind: Kind::Run, command, enabled: !off })
    }

    /// Everything that starts it at logon (two would be a fault, see `plan`).
    pub fn entries(p: &Place) -> Vec<Entry> {
        task_entry(&p.task).into_iter().chain(run_entry(&p.value)).collect()
    }

    fn remove_run(value: &str) {
        reg::delete_value(reg::HKCU, RUN, value);
        reg::delete_value(reg::HKCU, APPROVED, value);
    }

    fn register(p: &Place, exe: &Path, args: &str, enabled: bool) -> Result<(), windows::core::Error> {
        let sid = crate::platform::user_sid().ok_or_else(windows::core::Error::empty)?;
        let xml = task_xml(&sid, p.about, exe, args, enabled);
        // The user may change and delete it even when it was registered by an elevated installer.
        let sddl = format!("D:(A;;FA;;;BA)(A;;FA;;;SY)(A;;FA;;;{sid})");
        scheduler(|root| {
            let none = VARIANT::default();
            let (name, xml) = (BSTR::from(p.task.as_str()), BSTR::from(xml.as_str()));
            // SAFETY: calls on this thread's own interfaces, every string owned here.
            let put = |sddl: &VARIANT| unsafe {
                root.RegisterTask(&name, &xml, TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, sddl)
            };
            put(&VARIANT::from(BSTR::from(sddl.as_str()))).or_else(|_| put(&none)).map(|_| ())
        })
    }

    /// Switch it on (or register it switched off): the task, and the Run entry only where Windows
    /// refuses the task. Returns which one it is now.
    pub fn turn_on(p: &Place, exe: &Path, args: &str, enabled: bool) -> Result<Kind, String> {
        let refused = match register(p, exe, args, enabled) {
            Ok(()) => {
                remove_run(&p.value);
                return Ok(Kind::Task);
            }
            Err(e) => e.message(),
        };
        // a task that is there and can't be rewritten must not get a second start next to it
        if task_entry(&p.task).is_some_and(|t| t.enabled) {
            remove_run(&p.value);
            return Ok(Kind::Task);
        }
        if enabled {
            let cmd = format!("\"{}\" {args}", exe.display());
            if !reg::set_string(reg::HKCU, RUN, &p.value, cmd.trim_end()) {
                return Err(format!("Windows refuses the logon task ({refused}) and the Run entry"));
            }
            reg::delete_value(reg::HKCU, APPROVED, &p.value);
        }
        Ok(Kind::Run)
    }

    /// Remove both. True if there was anything.
    pub fn turn_off(p: &Place) -> Result<bool, String> {
        let had = !entries(p).is_empty();
        remove_run(&p.value);
        let gone = scheduler(|root| {
            // SAFETY: calls on this thread's own interfaces.
            unsafe {
                let name = BSTR::from(p.task.as_str());
                match root.DeleteTask(&name, 0) {
                    Err(e) if e.code().0 as u32 == NOT_FOUND => Ok(()),
                    // not ours to delete (registered by somebody elevated): switched off is enough
                    Err(_) => root.GetTask(&name)?.SetEnabled(VARIANT_BOOL::from(false)),
                    ok => ok,
                }
            }
        });
        gone.map(|()| had).map_err(|e| format!("could not remove the logon task: {}", e.message()))
    }

    /// termwallw (no console window) in this binary's folder, else this binary.
    pub fn windowless(dir: &Path) -> PathBuf {
        let w = dir.join("termwallw.exe");
        if w.is_file() { w } else { std::env::current_exe().unwrap_or(w) }
    }

    pub fn exe_dir() -> PathBuf {
        std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
    }

    /// The servers or hosts running from this folder.
    pub fn running(dir: &Path, what: What) -> Vec<u32> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let Ok(mut sys) = System::new() else { return Vec::new() };
        let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always);
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let me = std::process::id();
        let mut out = Vec::new();
        for p in sys.processes().values() {
            let Some(exe) = p.exe().filter(|e| e.parent().is_some_and(|d| crate::integrate::same_file(d, dir))) else { continue };
            let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            let host =
                p.cmd().get(1).is_some_and(|a| a == "host" || a == "--host") && !p.cmd().iter().any(|a| a == "on" || a == "off");
            let server = p.cmd().len() <= 1;
            let wanted = if what == What::Host { host } else { server };
            if p.pid().as_u32() != me && (stem == "termwall" || stem == "termwallw") && wanted {
                out.push(p.pid().as_u32());
            }
        }
        out
    }

    /// Start it now. Through its task when there is one: then it isn't a child of the terminal or
    /// installer that asked (closing those can take their children along, and an unattended
    /// installer may wait for them). Otherwise as a process of its own.
    pub fn start(what: What, args: &str) -> bool {
        let dir = exe_dir();
        let before = running(&dir, what);
        let came_up = |wait: Duration| {
            let t = Instant::now();
            while t.elapsed() < wait {
                if running(&dir, what).iter().any(|p| !before.contains(p)) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            false
        };
        let p = place(what);
        if task_entry(&p.task).is_some_and(|t| t.enabled) {
            // SAFETY: a call on this thread's own interfaces.
            let run =
                scheduler(|root| unsafe { root.GetTask(&BSTR::from(p.task.as_str()))?.Run(&VARIANT::default()).map(|_| ()) });
            if run.is_ok() && came_up(Duration::from_secs(4)) {
                return true;
            }
        }
        let exe = windowless(&dir);
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        const BREAKAWAY: u32 = 0x0100_0000; // out of the terminal's job, where that is allowed
        [DETACHED | BREAKAWAY, DETACHED].into_iter().any(|flags| {
            let mut c = Command::new(&exe);
            c.raw_arg(args).current_dir(&dir).creation_flags(flags);
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
        })
    }

    /// `termwall autostart [on|off]`: the stats server at logon.
    pub fn cmd(args: &[String]) -> i32 {
        let p = place(What::Server);
        match args.first().map(String::as_str) {
            None | Some("status") => {}
            Some("on") => {
                let dir = exe_dir();
                if let Err(e) = turn_on(&p, &windowless(&dir), "", true) {
                    eprintln!("{e}");
                    return 1;
                }
            }
            Some("off") => {
                if let Err(e) = turn_off(&p) {
                    eprintln!("{e}");
                    return 1;
                }
            }
            Some("host-is-on") => {
                // the installer's checkbox
                return if active(&entries(&place(What::Host))).is_some() { 0 } else { 1 };
            }
            Some("remove") => {
                // the uninstaller: the server's and the host's
                let ok = [What::Server, What::Host].into_iter().all(|w| turn_off(&place(w)).is_ok());
                return if ok { 0 } else { 1 };
            }
            Some(other) => {
                eprintln!("termwall autostart [on|off], not {other}");
                return 2;
            }
        }
        for (name, what) in [("server", What::Server), ("host", What::Host)] {
            let found = entries(&place(what));
            match active(&found) {
                Some(e) => println!("{name} at logon: on ({}): {}", e.how(), e.command),
                None if found.is_empty() => println!("{name} at logon: off"),
                None => println!("{name} at logon: off ({}, switched off)", found[0].how()),
            }
        }
        0
    }

    /// What the installer asks for once the files are in place: `first` or `update`, then
    /// `silent`, `host=on`, `host=off`, `ran=server`, `ran=host` as they apply.
    pub fn after_install(args: &[String]) -> i32 {
        let has = |w: &str| args.iter().any(|a| a == w);
        let (first, silent) = (has("first"), has("silent"));
        let dir = exe_dir();
        let exe = windowless(&dir);
        let server = place(What::Server);
        if let Plan::Register { enabled } = plan(first, &entries(&server)) {
            match turn_on(&server, &exe, "", enabled) {
                Ok(k) => println!("server at logon: {k:?}, on: {enabled}"),
                Err(e) => eprintln!("{e}"),
            }
        }
        let host = place(What::Host);
        let found = entries(&host);
        let was_on = active(&found).is_some();
        let opts = crate::host::autostart_state().map(|(_, o)| o).unwrap_or_default();
        let args_now = crate::host::autostart_args(&opts);
        if has("host=on") {
            match crate::host::webview2_version() {
                Ok(_) => {
                    let _ = turn_on(&host, &exe, &args_now, true).map_err(|e| eprintln!("{e}"));
                }
                Err(e) => eprintln!("no WebView2 runtime, so termwall host stays off: {e}"),
            }
        } else if has("host=off") {
            let _ = turn_off(&host).map_err(|e| eprintln!("{e}"));
        } else if let Plan::Register { enabled } = plan(false, &found) {
            let args = if was_on { args_now.clone() } else { args_of(&found).unwrap_or(args_now.clone()) };
            let _ = turn_on(&host, &exe, &args, enabled).map_err(|e| eprintln!("{e}"));
        }
        // Started now: what ran before the update, and everything in an install somebody watches.
        // A silent first install starts nothing: whoever runs it may be waiting for all of it.
        let host_on = active(&entries(&host)).is_some();
        if has("ran=server") || !silent {
            start(What::Server, "");
        }
        if (has("ran=host") && !has("host=off")) || (!silent && host_on) {
            start(What::Host, &crate::host::autostart_args(&opts));
        }
        0
    }

    /// The arguments of an entry that is switched off (its options are kept for when it isn't).
    fn args_of(found: &[Entry]) -> Option<String> {
        let words = crate::host::split_command_line(&found.first()?.command);
        let opts = crate::host::options_in(&words)?;
        Some(crate::host::autostart_args(&opts))
    }
}

#[cfg(not(windows))]
pub fn cmd(_args: &[String]) -> i32 {
    eprintln!("termwall autostart is for Windows; on Linux: systemctl --user enable termwall-api");
    2
}

#[cfg(not(windows))]
pub fn after_install(_args: &[String]) -> i32 {
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: Kind, enabled: bool) -> Entry {
        Entry { kind, command: "x".into(), enabled }
    }

    #[test]
    fn what_an_install_does_with_what_it_finds() {
        use Kind::{Run, Task};
        let on = Plan::Register { enabled: true };
        assert_eq!(plan(true, &[]), on, "a first install starts at logon");
        assert_eq!(plan(false, &[]), Plan::Leave, "removed by hand: an update doesn't bring it back");
        assert_eq!(plan(false, &[e(Run, true)]), on, "3.1.0's Run entry becomes the task");
        assert_eq!(plan(false, &[e(Run, false)]), Plan::Leave, "switched off in Task Manager");
        assert_eq!(plan(true, &[e(Run, false)]), Plan::Leave);
        assert_eq!(plan(false, &[e(Task, true)]), on);
        assert_eq!(plan(false, &[e(Task, false)]), Plan::Register { enabled: false }, "switched off in Task Scheduler");
        assert_eq!(plan(false, &[e(Task, true), e(Run, true)]), on, "two become one");
    }

    #[test]
    fn the_task_names_its_user_and_outlives_the_defaults() {
        let x = task_xml(
            "S-1-5-21-1",
            "a & b",
            Path::new("C:/Program Files/termwall/termwallw.exe"),
            r#"host --audio-device "A&B""#,
            false,
        );
        assert_eq!(x.matches("<UserId>S-1-5-21-1</UserId>").count(), 2, "the trigger and the principal");
        assert!(x.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>") && x.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(x.contains("<Arguments>host --audio-device &quot;A&amp;B&quot;</Arguments>") && x.contains("a &amp; b"));
        assert!(x.contains("<Priority>5</Priority>\n    <Enabled>false</Enabled>"));
        assert!(!task_xml("S", "a", Path::new("x.exe"), "", true).contains("<Arguments>"));
    }

    /// The real Task Scheduler and registry, under names of their own.
    #[cfg(windows)]
    #[test]
    fn registered_for_real_and_never_twice() {
        use crate::platform::reg;
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        let id = std::process::id();
        let p = Place { task: format!("termwall-test-{id}"), value: format!("termwall-test-{id}"), about: "a termwall test" };
        struct Clean<'a>(&'a Place);
        impl Drop for Clean<'_> {
            fn drop(&mut self) {
                let _ = turn_off(self.0);
            }
        }
        let _clean = Clean(&p);
        let exe = Path::new(r"C:\Windows\System32\where.exe");
        assert!(entries(&p).is_empty());

        // 3.1.0 left a Run entry; switching on makes it the task
        assert!(reg::set_string(reg::HKCU, RUN, &p.value, r#""C:\old\termwallw.exe""#));
        assert_eq!(entries(&p), [Entry { kind: Kind::Run, command: r#""C:\old\termwallw.exe""#.into(), enabled: true }]);
        assert_eq!(turn_on(&p, exe, "host --monitor 2", true), Ok(Kind::Task), "a user may register their own logon task");
        let cmd = r#""C:\Windows\System32\where.exe" host --monitor 2"#;
        assert_eq!(entries(&p), [Entry { kind: Kind::Task, command: cmd.into(), enabled: true }], "and the Run entry is gone");

        // rewritten switched off, then removed
        assert_eq!(turn_on(&p, exe, "", false), Ok(Kind::Task));
        assert_eq!(entries(&p).iter().map(|e| (e.kind, e.enabled)).collect::<Vec<_>>(), [(Kind::Task, false)]);
        assert_eq!(turn_off(&p), Ok(true));
        assert_eq!(turn_off(&p), Ok(false), "nothing left");

        // Task Manager's switch is read
        assert!(reg::set_string(reg::HKCU, RUN, &p.value, "x"));
        assert!(reg::set_bytes(reg::HKCU, APPROVED, &p.value, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!entries(&p)[0].enabled);
        assert_eq!(turn_off(&p), Ok(true));
        assert!(reg::read_bytes(reg::HKCU, APPROVED, &p.value).is_none(), "no leftover that would switch the next one off");
    }
}
