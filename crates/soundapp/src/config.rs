// Persistent user configuration (Phase 3.5).
//
// A tiny dependency-free JSON store kept in `user.json` next to the executable
// (falling back to `target/user.json`). SoundFonts live in the sibling
// `soundfonts/` folder. Values are written by the Settings window's
// "Save Configuration" button and auto-saved on a clean exit, then restored on the
// next launch. Absent file → sensible defaults (dark mode on, per accessibility).

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct UserConfig {
    pub dark_mode: bool,
    pub ui_zoom: f32,
    pub master_vol: f32,
    pub show_controls: bool,
    pub chk_locked: bool,
    pub sw_hq_mode: bool,
    pub sw_keep_tray: bool,
    pub output_device: String,
    pub selected_soundfont: usize,
    /// Persisted window placement, `key x y w h visible;...` (logical units).
    /// Spaces only, never commas — the mini-JSON reader ends values at commas.
    pub window_geometry: String,
    /// Startup directory for the implicit playlist; empty = OS Music folder.
    pub default_dir: String,
}

impl Default for UserConfig {
    fn default() -> Self {
        Self {
            dark_mode: true,
            ui_zoom: 1.0,
            master_vol: 0.78,
            show_controls: true,
            chk_locked: false,
            // Off by default: HQ oversampling costs CPU on every decode and is
            // an explicit opt-in (owner decision 2026-11-02).
            sw_hq_mode: false,
            sw_keep_tray: false,
            output_device: String::new(),
            selected_soundfont: 0,
            window_geometry: String::new(),
            default_dir: String::new(),
        }
    }
}

impl UserConfig {
    /// Portable `user.json` beside the executable when that directory is
    /// writable; otherwise `%APPDATA%\SoundAppR\user.json` for installed builds.
    ///
    /// An installed copy always uses `%APPDATA%`: the installer replaces `app\`
    /// wholesale on every update, so a settings file written there would be
    /// lost. The receipt's presence decides, not its `complete` flag — an
    /// install interrupted halfway must not fall back into that folder either.
    pub fn path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let installed = dir
                    .parent()
                    .map(|root| root.join("install.json").exists())
                    .unwrap_or(false);
                if !installed {
                    let portable = dir.join("user.json");
                    if portable.exists() || dir_writable(dir) {
                        return portable;
                    }
                }
            }
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("SoundAppR").join("user.json");
        }
        PathBuf::from("target").join("user.json")
    }

    pub fn soundfonts_dir() -> PathBuf {
        Self::path().with_file_name("soundfonts")
    }

    /// Selected output device, or `None` for the OS default device.
    pub fn output_device_name(&self) -> Option<&str> {
        (!self.output_device.is_empty()).then_some(self.output_device.as_str())
    }

    pub fn bundled_soundfonts_dir() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.join("soundfonts"))
    }

    /// Load the config, falling back to defaults when the file is missing or malformed.
    pub fn load() -> Self {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    /// Serialize and write the config. Failures are surfaced to the caller (the
    /// Settings window reports them; the exit path reports via stderr).
    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&path, self.to_json())
    }

    fn to_json(&self) -> String {
        format!(
            "{{\n  \"dark_mode\": {},\n  \"ui_zoom\": {:.4},\n  \"master_vol\": {:.4},\n  \
             \"show_controls\": {},\n  \"chk_locked\": {},\n  \"sw_hq_mode\": {},\n  \
             \"sw_keep_tray\": {},\n  \"output_device\": \"{}\",\n  \
             \"selected_soundfont\": {},\n  \"window_geometry\": \"{}\",\n  \
             \"default_dir\": \"{}\"\n}}\n",
            self.dark_mode,
            self.ui_zoom,
            self.master_vol,
            self.show_controls,
            self.chk_locked,
            self.sw_hq_mode,
            self.sw_keep_tray,
            self.output_device.replace('\\', "\\\\").replace('"', "\\\""),
            self.selected_soundfont,
            self.window_geometry.replace('\\', "\\\\").replace('"', "\\\""),
            self.default_dir.replace('\\', "\\\\").replace('"', "\\\""),
        )
    }

    /// Tolerant reader: extracts each known key by name and keeps the default on any
    /// missing / unparseable value, so a hand-edited or truncated file still loads.
    fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        if let Some(v) = json_bool(text, "dark_mode") {
            cfg.dark_mode = v;
        }
        if let Some(v) = json_f32(text, "ui_zoom") {
            cfg.ui_zoom = v.clamp(0.75, 2.0);
        }
        if let Some(v) = json_f32(text, "master_vol") {
            cfg.master_vol = v.clamp(0.0, 2.0);
        }
        if let Some(v) = json_bool(text, "show_controls") {
            cfg.show_controls = v;
        }
        if let Some(v) = json_bool(text, "chk_locked") {
            cfg.chk_locked = v;
        }
        if let Some(v) = json_bool(text, "sw_hq_mode") {
            cfg.sw_hq_mode = v;
        }
        if let Some(v) = json_bool(text, "sw_keep_tray") {
            cfg.sw_keep_tray = v;
        }
        if let Some(v) = json_string(text, "output_device") {
            cfg.output_device = v;
        }
        if let Some(v) = json_usize(text, "selected_soundfont") {
            cfg.selected_soundfont = v;
        }
        if let Some(v) = json_string(text, "window_geometry") {
            cfg.window_geometry = v;
        }
        if let Some(v) = json_string(text, "default_dir") {
            cfg.default_dir = v;
        }
        cfg
    }
}

/// The raw text after `"key":` up to the next `,` / `}` / newline.
fn value_str<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let colon = rest.find(':')? + 1;
    let rest = rest[colon..].trim_start();
    let end = rest
        .find(|c: char| c == ',' || c == '}' || c == '\n' || c == '\r')
        .unwrap_or(rest.len());
    Some(rest[..end].trim())
}

fn json_bool(text: &str, key: &str) -> Option<bool> {
    match value_str(text, key)? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn json_f32(text: &str, key: &str) -> Option<f32> {
    value_str(text, key)?.parse().ok()
}

fn json_usize(text: &str, key: &str) -> Option<usize> {
    value_str(text, key)?.parse().ok()
}

fn json_string(text: &str, key: &str) -> Option<String> {
    let raw = value_str(text, key)?;
    let raw = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(raw.len());
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

fn dir_writable(dir: &std::path::Path) -> bool {
    let probe = dir.join(format!(".soundapp-write-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let cfg = UserConfig {
            dark_mode: false,
            ui_zoom: 1.25,
            master_vol: 0.42,
            show_controls: false,
            chk_locked: true,
            sw_hq_mode: false,
            sw_keep_tray: true,
            output_device: "Speakers (USB Audio)".to_string(),
            selected_soundfont: 3,
            window_geometry: "main 120 80 756 438 1;parameters 200 140 510 800 0".to_string(),
            default_dir: r"D:\Music\Albums".to_string(),
        };
        let back = UserConfig::parse(&cfg.to_json());
        assert_eq!(back, cfg);
    }

    #[test]
    fn missing_values_keep_defaults() {
        let back = UserConfig::parse("{\n  \"dark_mode\": false\n}");
        assert!(!back.dark_mode);
        assert_eq!(back.master_vol, UserConfig::default().master_vol);
        // HQ oversampling is opt-in (owner decision 2026-11-02).
        assert!(!back.sw_hq_mode);
    }
}
