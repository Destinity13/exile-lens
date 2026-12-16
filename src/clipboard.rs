//! Clipboard access that works while the game (XWayland) has focus: Wayland data-control
//! protocol first (KWin supports it), X11 selection as fallback.

use std::time::Duration;

pub fn read() -> Option<String> {
    let mut cb = arboard::Clipboard::new().ok()?;
    cb.get_text().ok()
}

pub fn clear() {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(String::new());
    }
}

/// GGG overlay rule: the clipboard may be read only once per key press. So we give the game a
/// fixed moment to put the item text there and then read exactly once.
pub fn read_once_after(delay: Duration) -> Option<String> {
    std::thread::sleep(delay);
    read().filter(|t| t.contains("Rarity:"))
}
