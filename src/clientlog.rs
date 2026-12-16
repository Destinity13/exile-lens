//! Reads the game's own log (Client.txt) to know the current character, zone and session.
//! Read-only, the game is never touched (GGG overlay rules allow log data the user knows about).

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::Instant;

static AREAS_JSON: &str = include_str!("../data/areas.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Area {
    pub id: String,
    pub act: Option<u32>,
    pub lvl: Option<u32>,
    pub town: bool,
    pub wp: bool,
    #[serde(default)]
    pub conn: Vec<String>,
}

pub static AREAS: Lazy<HashMap<String, Area>> = Lazy::new(|| serde_json::from_str(AREAS_JSON).unwrap_or_default());
static BY_ID: Lazy<HashMap<String, String>> = Lazy::new(|| AREAS.iter().map(|(n, a)| (a.id.clone(), n.clone())).collect());

static RE_ENTER: Lazy<Regex> = Lazy::new(|| Regex::new(r"\] : You have entered (.+?)\.?\s*$").unwrap());
static RE_GEN: Lazy<Regex> = Lazy::new(|| Regex::new(r#"Generating level (\d+) area "([^"]+)""#).unwrap());
static RE_LEVEL: Lazy<Regex> = Lazy::new(|| Regex::new(r"\] : (\S+) \(([^)]+)\) is now level (\d+)").unwrap());
static RE_FROM: Lazy<Regex> = Lazy::new(|| Regex::new(r"\] @From (?:<[^>]*> )?([^:]+): (.+)$").unwrap());
static RE_BUY: Lazy<Regex> = Lazy::new(|| Regex::new(r#"would like to buy your (.+?) listed for ([\d.,]+) (.+?) in (.+?)(?: \(stash tab "([^"]*)"; position: left (\d+), top (\d+)\))?\.?\s*$"#).unwrap());
static RE_SLAIN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\] : (\S+) has been slain\.").unwrap());

#[derive(Debug, Clone, Serialize, Default)]
pub struct ZoneInfo {
    pub name: String,
    pub id: String,
    pub area_level: Option<u32>,
    pub act: Option<u32>,
    pub town: bool,
    pub waypoint: bool,
    pub kind: String, // campaign | town | map | hideout | other
    pub exits: Vec<String>,
    pub next_story: Option<String>,
    pub act_progress: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TradeRequest {
    pub time: String,
    pub buyer: String,
    pub item: String,
    pub amount: String,
    pub currency: String,
    pub tab: String,
    pub left: Option<u32>,
    pub top: Option<u32>,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct CharState {
    pub trades: Vec<TradeRequest>,
    pub name: String,
    pub class: String,
    pub level: Option<u32>,
    pub zone: ZoneInfo,
    pub session_minutes: u64,
    pub levels_gained: u32,
    pub deaths: u32,
    pub maps_done: u32,
    pub maps_per_hour: f64,
    pub zones_visited: u32,
    pub level_advice: String,
    pub log_found: bool,
}

pub struct ClientLog {
    path: Option<PathBuf>,
    pos: u64,
    started: Instant,
    pub state: CharState,
    start_level: Option<u32>,
    last_map: String,
    pub new_trades: Vec<TradeRequest>,
}

fn zone_kind(id: &str, name: &str, town: bool) -> &'static str {
    if name.contains("Hideout") {
        "hideout"
    } else if town {
        "town"
    } else if id.starts_with("Map") {
        "map"
    } else if id.starts_with('G') || id.starts_with('C') || id.starts_with('P') {
        "campaign"
    } else {
        "other"
    }
}

/// Campaign ids look like G1_4, G1_13_2, G2_4_1: order by act, then the numbers
fn story_key(id: &str) -> Option<Vec<u32>> {
    let rest = id.strip_prefix('G')?;
    let parts: Option<Vec<u32>> = rest.split('_').map(|p| p.parse::<u32>().ok()).collect();
    parts
}

pub fn zone_info(name: &str, id_hint: Option<&str>, gen_level: Option<u32>) -> ZoneInfo {
    let area = AREAS.get(name).cloned().or_else(|| id_hint.and_then(|i| BY_ID.get(i)).and_then(|n| AREAS.get(n)).cloned());
    let id = id_hint.map(String::from).or_else(|| area.as_ref().map(|a| a.id.clone())).unwrap_or_default();
    let mut z = ZoneInfo { name: name.to_string(), id: id.clone(), area_level: gen_level.or(area.as_ref().and_then(|a| a.lvl)), ..Default::default() };
    if let Some(a) = &area {
        z.act = a.act;
        z.town = a.town;
        z.waypoint = a.wp;
        let mut ex: Vec<String> = a.conn.iter().filter_map(|c| BY_ID.get(c).cloned()).filter(|n| n != name && !n.contains("Expedition")).collect();
        ex.dedup();
        z.exits = ex;
    }
    z.kind = zone_kind(&id, name, z.town).to_string();
    // next story zone and progress inside the act
    if let Some(k) = story_key(&id) {
        let act = k[0];
        let mut zones: Vec<(Vec<u32>, String)> = AREAS
            .iter()
            .filter_map(|(n, a)| story_key(&a.id).filter(|kk| kk[0] == act && kk.len() > 1).map(|kk| (kk, n.clone())))
            .collect();
        zones.sort();
        if let Some(pos) = zones.iter().position(|(kk, _)| *kk == k) {
            z.act_progress = Some((pos as u32 + 1, zones.len() as u32));
            z.next_story = zones.get(pos + 1).map(|x| x.1.clone());
        }
    }
    z
}

/// PoE experience penalty starts when the level gap exceeds 3 + level/16
fn advice(level: Option<u32>, area: Option<u32>, kind: &str) -> String {
    let (Some(l), Some(a)) = (level, area) else { return String::new() };
    if kind == "town" || kind == "hideout" {
        return String::new();
    }
    let safe = 3 + l / 16;
    if l + safe < a {
        format!("You are {} levels under this area. Experience is reduced and monsters hit hard.", a - l)
    } else if l > a + safe {
        format!("You are {} levels over this area. Experience is reduced, move on.", l - a)
    } else {
        "Your level fits this area. Full experience.".into()
    }
}

impl ClientLog {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut s = ClientLog { path, pos: 0, started: Instant::now(), state: CharState::default(), start_level: None, last_map: String::new(), new_trades: vec![] };
        s.bootstrap();
        s
    }

    /// Read the last part of the log to know the character and zone right away.
    fn bootstrap(&mut self) {
        let Some(p) = &self.path else { return };
        let Ok(mut f) = File::open(p) else { return };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let start = len.saturating_sub(2_000_000);
        let _ = f.seek(SeekFrom::Start(start));
        let mut buf = Vec::new();
        let _ = f.read_to_end(&mut buf);
        let text = String::from_utf8_lossy(&buf);
        self.state.log_found = true;
        for line in text.lines() {
            self.line(line, false);
        }
        self.pos = len;
        self.start_level = self.state.level;
        self.state.levels_gained = 0;
        self.state.deaths = 0;
        self.state.maps_done = 0;
        self.state.zones_visited = 0;
    }

    fn line(&mut self, l: &str, live: bool) {
        if let Some(c) = RE_GEN.captures(l) {
            let lvl: Option<u32> = c[1].parse().ok();
            let id = c[2].to_string();
            let name = BY_ID.get(&id).cloned().unwrap_or_else(|| id.clone());
            self.state.zone = zone_info(&name, Some(&id), lvl);
            if live {
                self.state.zones_visited += 1;
                if self.state.zone.kind == "map" && self.last_map != id {
                    self.state.maps_done += 1;
                    self.last_map = id;
                }
            }
        } else if let Some(c) = RE_ENTER.captures(l) {
            let name = c[1].to_string();
            if self.state.zone.name != name {
                self.state.zone = zone_info(&name, None, None);
            }
        } else if let Some(c) = RE_LEVEL.captures(l) {
            self.state.name = c[1].to_string();
            self.state.class = c[2].to_string();
            self.state.level = c[3].parse().ok();
            if live {
                self.state.levels_gained += 1;
            }
        } else if let Some(c) = RE_FROM.captures(l) {
            if let Some(b) = RE_BUY.captures(&c[2]) {
                let t = TradeRequest {
                    time: l.get(11..16).unwrap_or("").to_string(),
                    buyer: c[1].trim().to_string(),
                    item: b[1].to_string(),
                    amount: b[2].to_string(),
                    currency: b[3].to_string(),
                    tab: b.get(5).map(|m| m.as_str().to_string()).unwrap_or_default(),
                    left: b.get(6).and_then(|m| m.as_str().parse().ok()),
                    top: b.get(7).and_then(|m| m.as_str().parse().ok()),
                    raw: c[2].to_string(),
                };
                if live {
                    self.new_trades.push(t.clone());
                    self.state.trades.insert(0, t);
                    self.state.trades.truncate(20);
                }
            }
        } else if let Some(c) = RE_SLAIN.captures(l) {
            if live && (self.state.name.is_empty() || c[1] == self.state.name) {
                self.state.deaths += 1;
            }
        }
    }

    /// Read new log lines; returns true when something changed.
    pub fn poll(&mut self) -> bool {
        let Some(p) = self.path.clone() else { return false };
        let Ok(mut f) = File::open(&p) else { return false };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.pos {
            self.pos = 0; // log was rotated
        }
        let mut changed = false;
        if len > self.pos {
            let _ = f.seek(SeekFrom::Start(self.pos));
            let mut buf = Vec::new();
            let _ = f.read_to_end(&mut buf);
            self.pos = len;
            for line in String::from_utf8_lossy(&buf).lines() {
                self.line(line, true);
            }
            changed = true;
        }
        let mins = self.started.elapsed().as_secs() / 60;
        if mins != self.state.session_minutes {
            self.state.session_minutes = mins;
            changed = true;
        }
        let hours = (self.started.elapsed().as_secs_f64() / 3600.0).max(1.0 / 60.0);
        self.state.maps_per_hour = self.state.maps_done as f64 / hours;
        self.state.level_advice = advice(self.state.level, self.state.zone.area_level, &self.state.zone.kind);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn act1_zone() {
        let z = zone_info("The Grelwood", None, None);
        assert_eq!(z.act, Some(1));
        assert!(z.exits.iter().any(|e| e == "Clearfell"), "{:?}", z.exits);
        assert_eq!(z.next_story.as_deref(), Some("The Red Vale"));
    }
    #[test]
    fn parse_lines() {
        let mut c = ClientLog { path: None, pos: 0, started: Instant::now(), state: CharState::default(), start_level: None, last_map: String::new(), new_trades: vec![] };
        c.line(r#"2026/12/16 20:01:02 123 abc [DEBUG Client 1] Generating level 4 area "G1_4" with seed 1"#, true);
        c.line("2026/12/16 20:01:05 1 2 [INFO Client 1] : BlitzSchlaeger (Monk) is now level 9", true);
        assert_eq!(c.state.zone.name, "The Grelwood");
        assert_eq!(c.state.level, Some(9));
        assert_eq!(c.state.class, "Monk");
        c.line(r#"2026/12/16 20:02:00 1 2 [INFO Client 1] @From <GUILD> Buyer_One: Hi, I would like to buy your Storm Loop Sapphire Ring listed for 38 exalted in Conquerors of Wraeclast (stash tab "~price"; position: left 3, top 5)"#, true);
        assert_eq!(c.state.trades.len(), 1);
        let t = &c.state.trades[0];
        assert_eq!((t.buyer.as_str(), t.amount.as_str(), t.currency.as_str(), t.left, t.top), ("Buyer_One", "38", "exalted", Some(3), Some(5)));
    }
}
