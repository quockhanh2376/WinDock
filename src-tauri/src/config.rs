use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// User settings, persisted to %APPDATA%\WinDock\config.json.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Window position in physical (screen) pixels.
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub locked: bool,
    pub zoom: f64,
    pub opacity: f64,
    /// "dark" or "light"
    pub theme: String,
    /// Collapse to the header after 5 minutes without the mouse over the widget.
    pub auto_collapse: bool,
    /// Screen edge the widget is snapped to: "left" / "right" and "top" / "bottom".
    /// A snapped widget stays on that edge when its size changes.
    pub snap_x: Option<String>,
    pub snap_y: Option<String>,
    /// Names of NICs whose detail panel the user collapsed (details are shown by default).
    pub collapsed: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            locked: false,
            zoom: 1.0,
            opacity: 0.75,
            theme: "dark".into(),
            auto_collapse: true,
            snap_x: None,
            snap_y: None,
            collapsed: Vec::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)?;
    Some(base.join("WinDock").join("config.json"))
}

/// False on the first run after a (clean) install: no settings saved yet.
pub fn exists() -> bool {
    path().map(|p| p.exists()).unwrap_or(false)
}

pub fn load() -> Config {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(cfg: &Config) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(p, s);
    }
}
