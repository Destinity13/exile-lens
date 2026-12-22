//! Linux: the price check key. On KDE Plasma it is registered with the desktop's own shortcut
//! service: it works over every window, a new key is active at once, and it only exists while
//! Exile Lens runs. On other desktops the key is grabbed on the X server, which covers X11
//! sessions and games running through XWayland. The same X connection also notices Esc while
//! the panel is open (the game still gets the key, nothing is swallowed).

use crate::core::Ui;
use crate::keys::Combo;
use gtk::gio;
use gtk::glib;
use gtk::glib::prelude::*;
use serde_json::json;
use std::sync::mpsc;
use std::time::Duration;

const KDE: &str = "org.kde.kglobalaccel";
const COMPONENT: &str = "exile-lens";
const ACTION: &str = "price-check";

enum XCmd {
    Grab(Combo, mpsc::Sender<Result<(), String>>),
    Release,
    Esc(bool),
}

pub struct Hotkeys {
    kde: Option<gio::DBusConnection>,
    x11: Option<mpsc::Sender<XCmd>>,
    registered: bool,
}

fn action_id() -> Vec<String> {
    [COMPONENT, ACTION, "Exile Lens", "Price check"].iter().map(|s| s.to_string()).collect()
}

fn kde_call(conn: &gio::DBusConnection, method: &str, params: glib::Variant) -> Result<glib::Variant, String> {
    conn.call_sync(Some(KDE), "/kglobalaccel", "org.kde.KGlobalAccel", method, Some(&params), None, gio::DBusCallFlags::NONE, 2500, gio::Cancellable::NONE)
        .map_err(|e| format!("KDE shortcut service: {}", e.message()))
}

fn kde_bus() -> Option<gio::DBusConnection> {
    if std::env::var_os("EXILE_LENS_NO_KDE").is_some() {
        return None;
    }
    let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let r = conn
        .call_sync(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", Some(&(KDE,).to_variant()), None, gio::DBusCallFlags::NONE, 1500, gio::Cancellable::NONE)
        .ok()?;
    r.child_value(0).get::<bool>().unwrap_or(false).then_some(conn)
}

impl Hotkeys {
    pub fn new(tx: mpsc::Sender<Ui>) -> Self {
        let kde = kde_bus();
        if let Some(conn) = &kde {
            // versions before 0.5 bound the key to a launcher entry: that one is replaced
            let _ = kde_call(conn, "unregister", ("exile-lens-price-check.desktop", "_launch").to_variant());
            // A held key repeats. Newer KDE versions also report the release: once one has been
            // seen, presses are marked "key" and the core counts exactly one per physical press.
            // Without that the core falls back to its time rule.
            let released_seen = std::rc::Rc::new(std::cell::Cell::new(false));
            let (tx1, seen) = (tx.clone(), released_seen.clone());
            conn.signal_subscribe(Some(KDE), Some("org.kde.kglobalaccel.Component"), Some("globalShortcutPressed"), None, Some(COMPONENT), gio::DBusSignalFlags::NONE, move |_, _, _, _, _, p| {
                if p.n_children() >= 2 && p.child_value(1).str() == Some(ACTION) {
                    let cmd = if seen.get() { json!({"cmd": "price-check", "src": "key"}) } else { json!({"cmd": "price-check"}) };
                    let _ = tx1.send(Ui::Command(cmd.to_string()));
                }
            });
            let tx2 = tx.clone();
            conn.signal_subscribe(Some(KDE), Some("org.kde.kglobalaccel.Component"), Some("globalShortcutReleased"), None, Some(COMPONENT), gio::DBusSignalFlags::NONE, move |_, _, _, _, _, p| {
                if p.n_children() >= 2 && p.child_value(1).str() == Some(ACTION) {
                    released_seen.set(true);
                    let _ = tx2.send(Ui::Command(json!({"cmd": "key-up"}).to_string()));
                }
            });
        }
        let x11 = std::env::var_os("DISPLAY").map(|_| {
            let (ctx, crx) = mpsc::channel();
            std::thread::spawn(move || x11_thread(crx, tx));
            ctx
        });
        Hotkeys { kde, x11, registered: false }
    }

    /// Makes `c` the price check key. Ok: how it is registered. Err: why it could not be.
    pub fn set(&mut self, c: &Combo) -> Result<String, String> {
        if let Some(conn) = &self.kde {
            kde_call(conn, "doRegister", (action_id(),).to_variant())?;
            // 2 = the program is running, 4 = this key replaces what the desktop had stored
            let got = kde_call(conn, "setShortcut", (action_id(), vec![c.qt()], 6u32).to_variant())?;
            let got = got.child_value(0).get::<Vec<i32>>().unwrap_or_default();
            if got.contains(&c.qt()) {
                self.registered = true;
                return Ok("KDE shortcut".into());
            }
            return Err(format!("{} is already used by another shortcut on this desktop. Pick another key.", c.label()));
        }
        if let Some(x) = &self.x11 {
            let (rtx, rrx) = mpsc::channel();
            let _ = x.send(XCmd::Grab(c.clone(), rtx));
            return match rrx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Ok(())) => {
                    self.registered = true;
                    Ok("X11 key grab".into())
                }
                Ok(Err(e)) => Err(e),
                Err(_) => Err("The X server did not answer".into()),
            };
        }
        Err("This desktop offers no way to register a key from inside a program. Bind a key to \"exile-lens --price-check\" in its shortcut settings.".into())
    }

    /// Esc is only watched while the panel is open.
    pub fn watch_esc(&self, on: bool) {
        if let Some(x) = &self.x11 {
            let _ = x.send(XCmd::Esc(on));
        }
    }

    /// Quit: the key belongs to the desktop and the game again.
    pub fn release(&mut self) {
        if !self.registered {
            return;
        }
        self.registered = false;
        if let Some(conn) = &self.kde {
            let _ = kde_call(conn, "setInactive", (action_id(),).to_variant());
        }
        if let Some(x) = &self.x11 {
            let _ = x.send(XCmd::Release);
        }
    }
}

fn x11_thread(rx: mpsc::Receiver<XCmd>, tx: mpsc::Sender<Ui>) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xinput::{self, ConnectionExt as _};
    use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask};
    use x11rb::protocol::Event;

    let Ok((conn, screen)) = x11rb::connect(None) else { return };
    let root = conn.setup().roots[screen].root;
    let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let mapping = conn.get_keyboard_mapping(min, max - min + 1).ok().and_then(|c| c.reply().ok());
    let keycode = |sym: u32| -> Option<u8> {
        let m = mapping.as_ref()?;
        let per = (m.keysyms_per_keycode as usize).max(1);
        m.keysyms.chunks(per).position(|c| c.first() == Some(&sym)).map(|i| min + i as u8)
    };
    let esc = keycode(0xff1b);
    let xi = conn.xinput_xi_query_version(2, 2).ok().and_then(|c| c.reply().ok()).is_some();
    // Num Lock and Caps Lock count as modifiers on X11: the key is grabbed with and without them
    let locks = [ModMask::from(0u16), ModMask::M2, ModMask::LOCK, ModMask::M2 | ModMask::LOCK];
    let mut grabbed: Option<(u8, ModMask)> = None;
    let mut esc_on = false;
    // the key is physically down since the press that started a check (a held key repeats)
    let mut held = false;
    loop {
        let cmd = if grabbed.is_some() || esc_on {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        let idle = cmd.is_none();
        let ungrab = |g: &mut Option<(u8, ModMask)>| {
            if let Some((code, mods)) = g.take() {
                for l in locks {
                    let _ = conn.ungrab_key(code, root, mods | l);
                }
                let _ = conn.flush();
            }
        };
        match cmd {
            Some(XCmd::Grab(c, reply)) => {
                ungrab(&mut grabbed);
                let r = (|| -> Result<(u8, ModMask), String> {
                    let code = keycode(c.keysym()).ok_or(format!("Your keyboard layout has no {} key", c.key))?;
                    let mut mods = ModMask::from(0u16);
                    for (on, m) in [(c.ctrl, ModMask::CONTROL), (c.alt, ModMask::M1), (c.shift, ModMask::SHIFT), (c.meta, ModMask::M4)] {
                        if on {
                            mods |= m;
                        }
                    }
                    for l in locks {
                        let ok = conn.grab_key(false, root, mods | l, code, GrabMode::ASYNC, GrabMode::ASYNC).ok().map_or(false, |ck| ck.check().is_ok());
                        if !ok {
                            for l in locks {
                                let _ = conn.ungrab_key(code, root, mods | l);
                            }
                            let _ = conn.flush();
                            return Err(format!("{} is already used by another program. Pick another key.", c.label()));
                        }
                    }
                    Ok((code, mods))
                })();
                grabbed = r.as_ref().ok().copied();
                let _ = reply.send(r.map(|_| ()));
            }
            Some(XCmd::Release) => ungrab(&mut grabbed),
            Some(XCmd::Esc(on)) => {
                if xi && on != esc_on {
                    let mask = if on { u32::from(xinput::XIEventMask::RAW_KEY_PRESS) } else { 0 };
                    // device 1 = all master devices
                    let _ = conn.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: 1, mask: vec![mask.into()] }]);
                    let _ = conn.flush();
                    esc_on = on;
                }
            }
            None => {}
        }
        while let Ok(Some(ev)) = conn.poll_for_event() {
            match ev {
                Event::KeyPress(k) if grabbed.map_or(false, |(code, _)| code == k.detail) => {
                    // end the grab this key press started right away, so the copy shortcut that
                    // follows reaches the game
                    let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
                    let _ = conn.flush();
                    // one check per physical press: repeats of a held key are dropped here
                    if !held {
                        held = true;
                        let _ = tx.send(Ui::Command(json!({"cmd": "price-check", "src": "key"}).to_string()));
                    }
                }
                Event::XinputRawKeyPress(r) if esc_on && esc.map_or(false, |e| e as u32 == r.detail) => {
                    let _ = tx.send(Ui::Command(json!({"cmd": "esc"}).to_string()));
                }
                _ => {}
            }
        }
        if held {
            // ask the X server whether the key is still down
            let down = match grabbed {
                Some((code, _)) => conn.query_keymap().ok().and_then(|c| c.reply().ok()).map_or(false, |r| r.keys[(code / 8) as usize] & (1 << (code % 8)) != 0),
                None => false,
            };
            if !down {
                held = false;
                let _ = tx.send(Ui::Command(json!({"cmd": "key-up"}).to_string()));
            }
        }
        if idle {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
