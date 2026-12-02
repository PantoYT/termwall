//! `termwall aero`: not in the help. Vista's glass and logo over whatever was set; run again,
//! everything is back.

use crate::paths::Paths;
use crate::style;
use crate::util::{self, Map, Value};

fn glass(effects: Option<&Value>) -> Value {
    let mut list = effects.and_then(Value::as_array).cloned().unwrap_or_default();
    if !list.iter().any(|e| e == "aero") {
        list.push("aero".into());
    }
    Value::Array(list)
}

/// Switch it on, or off when it is on. What it replaces waits in aero.json next to termwall.toml;
/// a setting changed since then is left alone on the way back.
pub fn toggle(paths: &Paths) -> Result<bool, String> {
    let (file, kept) = (&paths.style_file, paths.style_dir().join("aero.json"));
    let now = style::ensure_config(file).ok().and_then(|f| style::load_config(&f).0).unwrap_or_default();
    if let Some(v) = util::read_json(&kept) {
        let map = |k: &str| v.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
        let (before, set) = (map("before"), map("set"));
        for (k, was) in &before {
            if now.get(k) == set.get(k).filter(|s| !s.is_null()) {
                style::write_value(file, None, k, (!was.is_null()).then(|| was.clone()))?;
            }
        }
        std::fs::remove_file(&kept).map_err(|e| e.to_string())?;
        return Ok(false);
    }
    let mut set = Map::new();
    set.insert("theme".into(), "vista".into());
    set.insert("effects".into(), glass(now.get("effects")));
    set.insert("logo".into(), "windows-vista".into());
    set.insert("logo_colors".into(), "own".into());
    set.insert("colors".into(), Value::Null); // a palette of one's own would win over the theme
    let before: Map = set.keys().map(|k| (k.clone(), now.get(k).cloned().unwrap_or(Value::Null))).collect();
    let text = serde_json::to_string_pretty(&serde_json::json!({"before": before, "set": set})).unwrap_or_default() + "\n";
    util::write_in_place(&kept, &util::native_newlines(&text)).map_err(|e| format!("{}: {e}", kept.display()))?;
    for (k, v) in &set {
        style::write_value(file, None, k, (!v.is_null()).then(|| v.clone()))?;
    }
    Ok(true)
}

pub fn cmd(paths: &Paths) -> i32 {
    match toggle(paths) {
        Ok(true) => {
            println!("transparency effects: on. Experience index: 5.9. termwall aero again puts everything back");
            let over = style::theme_overrides(&paths.style_file, &paths.theme_file);
            if ["theme", "effects", "logo", "logo_colors"].iter().any(|k| over.contains_key(*k)) {
                println!("(theme.json, livery's, still sets some of it for the wallpaper shown now)");
            }
            0
        }
        Ok(false) => {
            println!("transparency effects: off, everything as it was");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let td = util::TempDir::new().expect("temp dir");
        let p = Paths::in_dir(td.path());
        for (k, v) in [("theme", "nord"), ("effects", "crt"), ("logo", "arch")] {
            style::set_style(k, v, &p.style_file).unwrap();
        }
        let palette = crate::theme::builtin("mint").map(Value::Object);
        style::write_value(&p.style_file, None, "colors", palette.clone()).unwrap();
        let before = style::load_config(&p.style_file).0.unwrap();

        assert_eq!(toggle(&p), Ok(true));
        let st = style::read_style(&p.style_file, &p.theme_file, None);
        assert_eq!((&st["theme"], &st["logo"], &st["logo_colors"]), (&"vista".into(), &"windows-vista".into(), &"own".into()));
        assert_eq!(st["effects"], serde_json::json!(["crt", "aero"]));
        assert!(st.get("colors").is_none(), "or the theme wouldn't show");
        assert_eq!(toggle(&p), Ok(false));
        assert_eq!(style::load_config(&p.style_file).0.unwrap(), before);

        // a theme picked in between is the user's
        toggle(&p).unwrap();
        style::set_style("theme", "gruvbox", &p.style_file).unwrap();
        toggle(&p).unwrap();
        let st = style::read_style(&p.style_file, &p.theme_file, None);
        assert_eq!((&st["theme"], &st["logo"]), (&"gruvbox".into(), &"arch".into()));
        assert_eq!(Some(&st["colors"]), palette.as_ref());
        assert!(!p.style_dir().join("aero.json").exists());
    }
}
