//! Virtual keyboard (uinput) to send the copy shortcut to the game. One user hotkey press = one
//! copy, nothing else is automated (GGG third-party policy: one action per key press).

use evdev::{uinput::VirtualDeviceBuilder, AttributeSet, EventType, InputEvent, Key};
use std::sync::Mutex;
use std::time::Duration;

pub struct Keyboard {
    dev: Mutex<evdev::uinput::VirtualDevice>,
}

impl Keyboard {
    pub fn new() -> Result<Self, String> {
        let mut keys = AttributeSet::<Key>::new();
        for k in [Key::KEY_LEFTCTRL, Key::KEY_LEFTALT, Key::KEY_C, Key::KEY_LEFTSHIFT] {
            keys.insert(k);
        }
        let dev = VirtualDeviceBuilder::new()
            .map_err(|e| format!("/dev/uinput not accessible: {e}"))?
            .name("Exile Lens virtual keyboard")
            .with_keys(&keys)
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| format!("/dev/uinput not accessible: {e}"))?;
        // give the compositor a moment to register the new device
        std::thread::sleep(Duration::from_millis(150));
        Ok(Keyboard { dev: Mutex::new(dev) })
    }

    fn emit(&self, key: Key, down: bool) {
        let ev = InputEvent::new(EventType::KEY, key.code(), if down { 1 } else { 0 });
        if let Ok(mut d) = self.dev.lock() {
            let _ = d.emit(&[ev]);
        }
    }

    /// Ctrl+Alt+C = advanced item description in PoE2 (tiers and ranges); Ctrl+C = plain text.
    pub fn copy_item(&self, advanced: bool) {
        self.emit(Key::KEY_LEFTCTRL, true);
        if advanced {
            self.emit(Key::KEY_LEFTALT, true);
        }
        std::thread::sleep(Duration::from_millis(12));
        self.emit(Key::KEY_C, true);
        std::thread::sleep(Duration::from_millis(18));
        self.emit(Key::KEY_C, false);
        std::thread::sleep(Duration::from_millis(8));
        if advanced {
            self.emit(Key::KEY_LEFTALT, false);
        }
        self.emit(Key::KEY_LEFTCTRL, false);
    }
}
