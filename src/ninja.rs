//! poe.ninja PoE2 exchange prices (currency and stackables). Values are kept in Divine Orbs,
//! plus the Divine -> Exalted rate for display and to convert trade listings.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const UNIQUE_TYPES: &[&str] = &["UniqueWeapons", "UniqueArmours", "UniqueAccessories", "UniqueFlasks", "UniqueCharms", "UniqueJewels", "UniqueSanctumRelics", "UniqueTablets", "PrecursorTablets"];

const TYPES: &[&str] = &[
    "Currency", "Fragments", "Runes", "Essences", "Omens", "Expedition", "Delirium", "Breach", "Ritual", "UncutGems", "Abyss",
    "SoulCores", "LineageSupportGems", "Idols", "Verisium",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NinjaPrice {
    pub name: String,
    pub divine: f64,
    pub exalted: f64,
    pub volume: f64,
    /// change over the last 7 days in percent
    pub change7d: Option<f64>,
    pub sparkline: Vec<Option<f64>>,
    pub category: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub listings: u32,
    #[serde(default)]
    pub corrupted: bool,
}

#[derive(Clone)]
pub struct Ninja {
    agent: ureq::Agent,
    pub league: String,
    pub prices: HashMap<String, NinjaPrice>,
    /// uniques: lower-case name -> variants (corrupted / base)
    pub uniques: HashMap<String, Vec<NinjaPrice>>,
    /// 1 Divine = this many Exalted
    pub div_in_ex: f64,
    /// currency id ("exalted", "chaos", "divine", ...) -> value in Divine
    pub currency_div: HashMap<String, f64>,
    loaded: Option<Instant>,
    tried: Option<Instant>,
}

impl Ninja {
    pub fn new(league: &str) -> Self {
        Ninja {
            agent: ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent(crate::trade::USER_AGENT).build(),
            league: league.to_string(),
            prices: HashMap::new(),
            uniques: HashMap::new(),
            div_in_ex: 0.0,
            currency_div: HashMap::new(),
            loaded: None,
            tried: None,
        }
    }

    #[cfg(test)]
    pub fn mark_tried_for_test(&mut self) {
        self.tried = Some(Instant::now());
    }

    /// True while no new download is due: data younger than 30 minutes, or the last attempt
    /// (also a failed one) less than 5 minutes ago, so a poe.ninja outage is never hammered.
    pub fn fresh(&self) -> bool {
        self.loaded.map_or(false, |t| t.elapsed() < Duration::from_secs(30 * 60)) || self.tried.map_or(false, |t| t.elapsed() < Duration::from_secs(5 * 60))
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        self.tried = Some(Instant::now());
        let mut prices = HashMap::new();
        let mut cur = HashMap::new();
        let mut div_in_ex = self.div_in_ex;
        for t in TYPES {
            let url = format!(
                "https://poe.ninja/poe2/api/economy/exchange/current/overview?league={}&type={t}",
                crate::trade::urlencode(&self.league)
            );
            let v: serde_json::Value = match self.agent.get(&url).call() {
                Ok(r) => match r.into_json() {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("[ninja] {t}: unreadable answer: {e}");
                        continue;
                    }
                },
                Err(e) => {
                    eprintln!("[ninja] {t}: {e}");
                    continue;
                }
            };
            if *t == "Currency" {
                if let Some(r) = v["core"]["rates"]["exalted"].as_f64() {
                    div_in_ex = r;
                }
            }
            let mut names: HashMap<String, (String, String)> = HashMap::new();
            if let Some(items) = v["items"].as_array() {
                for it in items {
                    if let (Some(id), Some(name)) = (it["id"].as_str(), it["name"].as_str()) {
                        names.insert(id.to_string(), (name.to_string(), it["category"].as_str().unwrap_or(t).to_string()));
                    }
                }
            }
            if let Some(core) = v["core"]["items"].as_array() {
                for it in core {
                    if let (Some(id), Some(name)) = (it["id"].as_str(), it["name"].as_str()) {
                        names.entry(id.to_string()).or_insert((name.to_string(), t.to_string()));
                    }
                }
            }
            if let Some(lines) = v["lines"].as_array() {
                for l in lines {
                    let (Some(id), Some(pv)) = (l["id"].as_str(), l["primaryValue"].as_f64()) else { continue };
                    if *t == "Currency" {
                        cur.insert(id.to_string(), pv);
                    }
                    let Some((name, cat)) = names.get(id) else { continue };
                    prices.insert(
                        name.to_lowercase(),
                        NinjaPrice {
                            name: name.clone(),
                            divine: pv,
                            exalted: 0.0,
                            volume: l["volumePrimaryValue"].as_f64().unwrap_or(0.0),
                            change7d: l["sparkline"]["totalChange"].as_f64(),
                            sparkline: l["sparkline"]["data"].as_array().map(|a| a.iter().map(|x| x.as_f64()).collect()).unwrap_or_default(),
                            category: cat.clone(),
                            icon: None,
                            base: String::new(),
                            listings: 0,
                            corrupted: false,
                        },
                    );
                }
            }
        }
        if prices.is_empty() {
            return Err("poe.ninja unreachable".into());
        }
        let mut uniques: HashMap<String, Vec<NinjaPrice>> = HashMap::new();
        for t in UNIQUE_TYPES {
            let url = format!(
                "https://poe.ninja/poe2/api/economy/stash/current/item/overview?league={}&type={t}",
                crate::trade::urlencode(&self.league)
            );
            let Ok(r) = self.agent.get(&url).call() else { continue };
            let Ok(v) = r.into_json::<serde_json::Value>() else { continue };
            for l in v["lines"].as_array().into_iter().flatten() {
                let (Some(name), Some(pv)) = (l["name"].as_str(), l["primaryValue"].as_f64()) else { continue };
                uniques.entry(name.to_lowercase()).or_default().push(NinjaPrice {
                    name: name.to_string(),
                    divine: pv,
                    exalted: pv * div_in_ex,
                    volume: 0.0,
                    change7d: l["sparkLine"]["totalChange"].as_f64(),
                    sparkline: l["sparkLine"]["data"].as_array().map(|a| a.iter().map(|x| x.as_f64()).collect()).unwrap_or_default(),
                    category: t.to_string(),
                    icon: l["icon"].as_str().map(String::from),
                    base: l["baseType"].as_str().unwrap_or("").to_string(),
                    listings: l["listingCount"].as_u64().unwrap_or(0) as u32,
                    corrupted: l["corrupted"].as_bool().unwrap_or(false),
                });
            }
        }
        self.uniques = uniques;
        cur.insert("divine".into(), 1.0);
        if div_in_ex > 0.0 {
            cur.insert("exalted".into(), 1.0 / div_in_ex);
            for p in prices.values_mut() {
                p.exalted = p.divine * div_in_ex;
            }
        }
        self.prices = prices;
        crate::history::record(&self.league, self.prices.values().chain(self.uniques.values().flatten()));
        self.currency_div = cur;
        self.div_in_ex = div_in_ex;
        self.loaded = Some(Instant::now());
        Ok(())
    }

    /// Unique price: same base, same corrupted state when available
    pub fn unique(&self, name: &str, base: &str, corrupted: bool) -> Option<&NinjaPrice> {
        let v = self.uniques.get(&name.to_lowercase())?;
        v.iter()
            .filter(|p| p.base.is_empty() || p.base == base)
            .min_by_key(|p| (p.corrupted != corrupted) as u8)
    }

    pub fn lookup(&self, name: &str) -> Option<&NinjaPrice> {
        self.prices.get(&name.to_lowercase())
    }

    /// Convert an amount of a trade currency id ("exalted", "divine", "chaos", ...) to Exalted.
    pub fn to_exalted(&self, amount: f64, currency: &str) -> Option<f64> {
        let id = match currency { "exalted" | "exa" => "exalted", "divine" | "div" => "divine", other => other };
        let d = self.currency_div.get(id)?;
        if self.div_in_ex <= 0.0 { return None; }
        Some(amount * d * self.div_in_ex)
    }
}
