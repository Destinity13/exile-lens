//! The price check key as text ("Alt+D") and the numbers each platform needs to register it.

#[derive(Debug, Clone, PartialEq)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// "A" to "Z", "0" to "9", "F1" to "F12"
    pub key: String,
}

pub const DEFAULT: &str = "Alt+E";

/// Reads "Alt+D", "ctrl + shift + f5" and the like. A letter or digit needs Ctrl, Alt or the
/// Super key with it, otherwise it would fire while typing and playing.
pub fn parse(s: &str) -> Option<Combo> {
    let mut c = Combo { ctrl: false, alt: false, shift: false, meta: false, key: String::new() };
    for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => c.ctrl = true,
            "alt" => c.alt = true,
            "shift" => c.shift = true,
            "meta" | "super" | "win" => c.meta = true,
            k => {
                if !c.key.is_empty() {
                    return None;
                }
                let k = k.to_ascii_uppercase();
                let plain = k.len() == 1 && k.chars().all(|ch| ch.is_ascii_alphanumeric());
                let f = k.len() > 1 && k.starts_with('F') && k[1..].parse::<u8>().map_or(false, |n| (1..=12).contains(&n));
                if !plain && !f {
                    return None;
                }
                c.key = k;
            }
        }
    }
    if c.key.is_empty() || (c.f_number().is_none() && !(c.ctrl || c.alt || c.meta)) {
        return None;
    }
    Some(c)
}

/// The setting as it is used: what the user chose, or Alt+E when that cannot be read.
pub fn parse_or_default(s: &str) -> Combo {
    parse(s).or_else(|| parse(DEFAULT)).expect("default hotkey")
}

impl Combo {
    pub fn label(&self) -> String {
        let mut p: Vec<&str> = Vec::new();
        if self.ctrl {
            p.push("Ctrl");
        }
        if self.alt {
            p.push("Alt");
        }
        if self.shift {
            p.push("Shift");
        }
        if self.meta {
            p.push("Super");
        }
        p.push(&self.key);
        p.join("+")
    }

    pub fn f_number(&self) -> Option<u8> {
        if self.key.len() > 1 { self.key[1..].parse().ok() } else { None }
    }

    /// Qt key code with modifiers (KDE's shortcut service)
    #[cfg(unix)]
    pub fn qt(&self) -> i32 {
        let key = match self.f_number() {
            Some(n) => 0x0100_0030 + (n as i32 - 1),
            None => self.key.as_bytes()[0] as i32,
        };
        key | if self.shift { 0x0200_0000 } else { 0 } | if self.ctrl { 0x0400_0000 } else { 0 } | if self.alt { 0x0800_0000 } else { 0 } | if self.meta { 0x1000_0000 } else { 0 }
    }

    /// X11 keysym of the key itself
    #[cfg(unix)]
    pub fn keysym(&self) -> u32 {
        match self.f_number() {
            Some(n) => 0xffbe + (n as u32 - 1),
            None => self.key.to_ascii_lowercase().as_bytes()[0] as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_combos() {
        assert_eq!(parse("Alt+D").unwrap().label(), "Alt+D");
        assert_eq!(parse(" ctrl + shift+f5 ").unwrap().label(), "Ctrl+Shift+F5");
        assert_eq!(parse("F9").unwrap().label(), "F9");
        assert_eq!(parse("super+1").unwrap().label(), "Super+1");
        // a bare key, Shift+letter, two keys, unknown keys: not usable
        for bad in ["D", "Shift+D", "Alt+D+E", "Alt+", "Alt+Enter", "F13", "", "Ctrl+Alt"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        assert_eq!(parse_or_default("nonsense").label(), "Alt+E");
    }

    #[cfg(unix)]
    #[test]
    fn platform_codes() {
        assert_eq!(parse("Alt+E").unwrap().qt(), 0x0800_0045);
        assert_eq!(parse("Ctrl+Shift+F5").unwrap().qt(), 0x0700_0034);
        assert_eq!(parse("Alt+D").unwrap().keysym(), 0x64);
        assert_eq!(parse("F1").unwrap().keysym(), 0xffbe);
    }
}
