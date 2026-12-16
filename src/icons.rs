//! Official currency names and icons from the trade static data (images are served by GGG's CDN,
//! the overlay only links to them; nothing is redistributed).

use once_cell::sync::Lazy;
use serde::Serialize;
use std::collections::HashMap;

static STATIC: &str = include_str!("../data/trade2_static.json");

#[derive(Debug, Clone, Serialize)]
pub struct Icon {
    pub name: String,
    pub url: String,
}

pub static ICONS: Lazy<HashMap<String, Icon>> = Lazy::new(|| {
    let mut m = HashMap::new();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(STATIC) else { return m };
    for g in v["result"].as_array().into_iter().flatten() {
        for e in g["entries"].as_array().into_iter().flatten() {
            let (Some(id), Some(text), Some(img)) = (e["id"].as_str(), e["text"].as_str(), e["image"].as_str()) else { continue };
            let url = if img.starts_with("http") { img.to_string() } else { format!("https://web.poecdn.com{img}") };
            m.insert(id.to_string(), Icon { name: text.to_string(), url });
        }
    }
    m
});

/// Icons for the given currency ids plus the two base currencies.
pub fn for_ids<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<String, Icon> {
    let mut out = HashMap::new();
    for id in ids.chain(["exalted", "divine", "chaos"]) {
        if let Some(i) = ICONS.get(id) {
            out.insert(id.to_string(), i.clone());
        }
    }
    out
}

/// Icon by display name (for stackable items priced via poe.ninja)
pub fn by_name(name: &str) -> Option<Icon> {
    ICONS.values().find(|i| i.name.eq_ignore_ascii_case(name)).cloned()
}
