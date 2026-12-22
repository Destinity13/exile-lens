//! Settings in ~/.config/exile-lens/settings.json (created with defaults on first start).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Trade league; empty = newest challenge league from the trade API
    pub league: String,
    /// Optional POESESSID for higher trade limits (never leaves this machine except to pathofexile.com)
    pub poesessid: String,
    /// Panel anchored to "left" or "right" edge of the screen
    pub side: String,
    /// Distance from that edge in pixels (keeps the panel clear of the inventory)
    pub edge_margin: i32,
    pub top_margin: i32,
    /// Use Ctrl+Alt+C (advanced text with tiers and ranges)
    pub advanced_copy: bool,
    /// Hide when the mouse leaves the panel
    pub hide_on_leave: bool,
    /// UI scale (1.0 = 100 %)
    pub scale: f64,
    /// Path to the game's Client.txt (auto-detected when empty)
    pub client_log: String,
    /// Live search on the trade site for items without a poe.ninja price (rares)
    pub live_trade: bool,
    /// How the panel is shown: auto | wayland | x11
    pub display: String,
    /// Install new versions from the project's GitHub releases automatically
    pub auto_update: bool,
    /// Volume of the short sound for special items, 0.0 (off) to 1.0
    pub sound: f64,
    /// Offers used for live prices: "instant" (instant buyout) or "online" (in-person offers)
    pub offers: String,
    /// The price check key, e.g. "Alt+E"
    pub hotkey: String,
    /// Larger buttons and text for trackpads and controllers
    pub large_ui: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            league: String::new(),
            poesessid: String::new(),
            side: "right".into(),
            edge_margin: 980,
            top_margin: 140,
            advanced_copy: true,
            hide_on_leave: false,
            scale: 1.0,
            client_log: String::new(),
            live_trade: true,
            display: "auto".into(),
            auto_update: true,
            sound: 0.4,
            offers: "instant".into(),
            hotkey: "Alt+E".into(),
            large_ui: false,
        }
    }
}

pub fn dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("exile-lens")
}

pub fn load() -> Settings {
    let p = dir().join("settings.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => {
            let s = Settings::default();
            save(&s);
            s
        }
    }
}

pub fn save(s: &Settings) {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(d.join("settings.json"), j);
    }
}

/// Find Client.txt of a Steam (Proton) or standalone install.
pub fn find_client_log(s: &Settings) -> Option<PathBuf> {
    if !s.client_log.is_empty() {
        return Some(PathBuf::from(&s.client_log));
    }
    #[cfg(windows)]
    {
        // Steam libraries and the standalone client on any drive
        for drive in 'C'..='Z' {
            for dir in [
                r"Program Files (x86)\Steam\steamapps\common\Path of Exile 2",
                r"SteamLibrary\steamapps\common\Path of Exile 2",
                r"Steam\steamapps\common\Path of Exile 2",
                r"Program Files (x86)\Grinding Gear Games\Path of Exile 2",
                r"Games\Path of Exile 2",
            ] {
                let p = PathBuf::from(format!(r"{drive}:\{dir}\logs\Client.txt"));
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    let home = dirs::home_dir()?;
    let cands = [
        ".local/share/Steam/steamapps/common/Path of Exile 2/logs/Client.txt",
        ".steam/steam/steamapps/common/Path of Exile 2/logs/Client.txt",
        ".local/share/Steam/steamapps/common/Path of Exile 2/logs/LatestClient.txt",
    ];
    cands.iter().map(|c| home.join(c)).find(|p| p.exists())
}
