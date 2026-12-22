//! Linux: GTK window (layer-shell on Wayland, or an always-on-top popup through XWayland the way
//! Exiled Exchange 2 does it), uinput for the copy shortcut, a socket for the global shortcut.

use crate::core::{lock, panel_scale, serve_ui, Core, Services, Shell, Ui, NO_ITEM, PANEL_H, PANEL_W};
use crate::{clipboard, config, hotkey, input, keys, parser};
use gtk::prelude::*;
use gtk_layer_shell::LayerShell;
use serde_json::{json, Value};
use std::cell::Cell;
use std::io::{Read, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wry::WebViewBuilderExtUnix;

/// counts clipboard owner changes on the X server (the game copying an item is one)
static CLIP_EVENTS: AtomicU64 = AtomicU64::new(0);
static X11: AtomicBool = AtomicBool::new(false);
static KEYBOARD: Mutex<Option<input::Keyboard>> = Mutex::new(None);

fn socket_path() -> PathBuf {
    let dir = std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    dir.join("exile-lens.sock")
}

pub fn main(cmd: Option<String>) {
    let after_update = cmd.as_deref() == Some("after-update");
    if after_update {
        // the previous version is just closing: give it a moment to free the socket
        std::thread::sleep(Duration::from_millis(1200));
    } else if let Ok(mut s) = UnixStream::connect(socket_path()) {
        // forward to the running instance; never run two instances
        if let Some(c) = &cmd {
            let _ = s.write_all(c.as_bytes());
        }
        return;
    }
    // nothing is running: "quit" and "hide" have nothing to do and must not start the program
    if matches!(cmd.as_deref(), Some("quit") | Some("hide")) {
        return;
    }
    // the player quit Exile Lens: the hotkey alone does not bring it back, only starting it from
    // the menu or the next login does
    let stopped = config::dir().join("stopped");
    if cmd.is_some() && !after_update && stopped.exists() {
        eprintln!("[start] not started by {:?}: Exile Lens was quit, start it from the menu to use it again", cmd.as_deref().unwrap_or(""));
        return;
    }
    let _ = std::fs::remove_file(&stopped);
    let cmd = cmd.filter(|c| c != "after-update");
    let x11 = backend_is_x11();
    X11.store(x11, SeqCst);
    std::env::set_var("GDK_BACKEND", if x11 { "x11" } else { "wayland" });
    run(cmd, x11, after_update || std::env::var_os("EXILE_LENS_BACKEND").is_some());
}

/// How the panel window is shown: "wayland" = layer-shell surface, "x11" = always-on-top popup
/// through XWayland. Setting `display`: auto | wayland | x11.
fn backend_is_x11() -> bool {
    match std::env::var("EXILE_LENS_BACKEND").ok().as_deref() {
        Some("x11") => return true,
        Some("wayland") => return false,
        _ => {}
    }
    let d = config::load().display;
    d == "x11" || (d != "wayland" && std::env::var_os("WAYLAND_DISPLAY").is_none())
}

pub fn warm_up() -> Result<(), String> {
    let k = input::Keyboard::new()?;
    *lock(&KEYBOARD) = Some(k);
    Ok(())
}

/// Can the copy shortcut be sent to the game? (status list)
pub fn input_state() -> (bool, String) {
    if lock(&KEYBOARD).is_some() {
        (true, "virtual keyboard ready".into())
    } else {
        (false, "the virtual keyboard is not available (/dev/uinput), so the item text cannot be copied".into())
    }
}

/// Desktop and display path, without anything personal (diagnostics)
pub fn describe() -> String {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "unknown".into());
    format!("Linux, desktop {}, {} session, panel {}", var("XDG_CURRENT_DESKTOP"), var("XDG_SESSION_TYPE"), if X11.load(SeqCst) { "through X11/XWayland" } else { "as a Wayland layer" })
}

pub fn before_restart() {
    let _ = std::fs::remove_file(socket_path());
}

pub fn open_url(u: &str) {
    let _ = std::process::Command::new("xdg-open").arg(u).spawn();
}

pub fn get_clipboard() -> Option<String> {
    clipboard::read()
}

/// Last way to read the clipboard: ask the desktop itself (KDE Klipper, or wl-paste).
pub fn clipboard_fallback() -> Option<String> {
    let tries: [(&str, &[&str]); 3] = [
        ("qdbus6", &["org.kde.klipper", "/klipper", "getClipboardContents"]),
        ("qdbus", &["org.kde.klipper", "/klipper", "getClipboardContents"]),
        ("wl-paste", &["--no-newline", "--type", "text"]),
    ];
    for (cmd, args) in tries {
        if let Ok(o) = std::process::Command::new(cmd).args(args).output() {
            if o.status.success() && !o.stdout.is_empty() {
                return String::from_utf8(o.stdout).ok();
            }
        }
    }
    None
}

pub fn set_clipboard(t: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(t.to_string());
    }
}

pub fn notify(title: &str, body: &str) {
    let ok = std::process::Command::new("notify-send").args(["-a", "Exile Lens", "-i", "dialog-information", title, body]).spawn().is_ok();
    if !ok {
        // fall back to the freedesktop notification service over D-Bus (gdbus ships with glib)
        let _ = std::process::Command::new("gdbus")
            .args(["call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications",
                "--method", "org.freedesktop.Notifications.Notify", "Exile Lens", "0", "dialog-information", title, body, "[]", "{}", "8000"])
            .spawn();
    }
}

/// The icon in the system tray (KDE Plasma and other desktops with StatusNotifierItem): shows
/// that Exile Lens runs, and is the way to open the panel and to quit.
struct Tray {
    tx: mpsc::Sender<Ui>,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "exile-lens".into()
    }
    fn title(&self) -> String {
        "Exile Lens".into()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "Exile Lens".into(), description: format!("Hover an item in Path of Exile 2 and press {}", crate::core::hotkey_label()), ..Default::default() }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        // a brass diamond on dark, drawn here so no image file has to ship
        let n = 32i32;
        let mut data = Vec::with_capacity((n * n * 4) as usize);
        for y in 0..n {
            for x in 0..n {
                let d = (x - n / 2).abs() + (y - n / 2).abs();
                let c: [u8; 4] = if d <= 9 { [255, 226, 196, 138] } else if d <= 13 { [255, 184, 148, 90] } else if d <= 15 { [255, 20, 16, 12] } else { [0, 0, 0, 0] };
                data.extend_from_slice(&c);
            }
        }
        vec![ksni::Icon { width: n, height: n, data }]
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Ui::Command(json!({"cmd": "toggle"}).to_string()));
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let item = |label: &str, cmd: &'static str| -> ksni::MenuItem<Self> {
            StandardItem { label: label.into(), activate: Box::new(move |t: &mut Self| { let _ = t.tx.send(Ui::Command(json!({"cmd": cmd}).to_string())); }), ..Default::default() }.into()
        };
        vec![item("Show or hide panel", "toggle"), item("Check for updates", "update-check"), ksni::MenuItem::Separator, item("Quit Exile Lens", "quit")]
    }
}

/// Step 1 of a price check: exactly one copy in the game and exactly one clipboard read.
pub fn read_item(settings: &Mutex<config::Settings>, tx: &mpsc::Sender<Ui>, debug: bool) -> Result<parser::Item, String> {
    let advanced = lock(settings).advanced_copy;
    // Event mode (X11): the game taking the clipboard tells us the moment the item text is there.
    // It is used once such an event has been seen at all; until then the fixed-delay way is used.
    let event_mode = X11.load(SeqCst) && CLIP_EVENTS.load(SeqCst) > 0;
    if !event_mode {
        // clear first (a write, not a read) so old text can't be mistaken for the new item
        clipboard::clear();
        std::thread::sleep(Duration::from_millis(40));
    }
    let before = CLIP_EVENTS.load(SeqCst);
    {
        let k = lock(&KEYBOARD);
        let mut k = k;
        // right after the start the virtual keyboard may still be on its way: wait for it briefly
        let t = Instant::now();
        while k.is_none() && !debug && t.elapsed() < Duration::from_millis(1500) {
            drop(k);
            std::thread::sleep(Duration::from_millis(25));
            k = lock(&KEYBOARD);
        }
        match k.as_ref() {
            // the only place where keys are sent: Ctrl(+Alt)+C, once
            Some(k) => k.copy_item(advanced),
            None if debug => {}
            None => return Err("Virtual keyboard not ready (/dev/uinput)".into()),
        }
    }
    let text = if event_mode {
        let start = Instant::now();
        while CLIP_EVENTS.load(SeqCst) == before {
            if start.elapsed() > Duration::from_millis(600) {
                return Err(NO_ITEM.to_string());
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        std::thread::sleep(Duration::from_millis(12));
        let (rtx, rrx) = mpsc::channel();
        let _ = tx.send(Ui::ReadClip(rtx));
        rrx.recv_timeout(Duration::from_millis(600)).ok().flatten().filter(|t| t.contains("Rarity:"))
    } else {
        clipboard::read_once_after(Duration::from_millis(300))
    };
    let text = text.ok_or(NO_ITEM.to_string())?;
    parser::parse(&text).ok_or("Could not read this item".to_string())
}

/// X11 mode: put the popup on the monitor under the mouse, at the configured edge distance.
fn place_x11(win: &gtk::Window, s: &config::Settings) {
    let Some(display) = gtk::gdk::Display::default() else { return };
    let mon = display
        .default_seat()
        .and_then(|seat| seat.pointer())
        .map(|p| p.position())
        .and_then(|(_, x, y)| display.monitor_at_point(x, y))
        .or_else(|| display.primary_monitor())
        .or_else(|| display.monitor(0));
    let Some(g) = mon.map(|m| m.geometry()) else { return };
    // the panel must always fit on the monitor, whatever size is set
    let dpi = gtk::prelude::GtkWindowExt::screen(win).map_or(96.0, |sc| sc.resolution());
    let mut k = panel_scale(s, dpi / 96.0);
    k = k.min((g.height() - 20) as f64 / 420.0).min((g.width() - 20) as f64 / PANEL_W as f64).max(0.5);
    let w = (PANEL_W as f64 * k).round() as i32;
    let top = s.top_margin.clamp(0, (g.height() - (420.0 * k) as i32 - 10).max(0));
    let h = ((PANEL_H as f64 * k).round() as i32).min(g.height() - top - 10).max(300);
    let x = if s.side == "left" { g.x() + s.edge_margin } else { g.x() + g.width() - s.edge_margin - w };
    let x = x.clamp(g.x(), (g.x() + g.width() - w).max(g.x()));
    win.resize(w, h);
    win.move_(x, g.y() + top);
}

struct GtkShell {
    win: gtk::Window,
    webview: wry::WebView,
    settings: Arc<Mutex<config::Settings>>,
    x11: bool,
    /// did GTK ever paint the panel? (self-check for the display fallback)
    drawn: Arc<AtomicBool>,
    shown_at: Rc<Cell<Option<Instant>>>,
    content: f64,
    region_for: (f64, f64),
    drag: Option<(i32, i32, i32, i32)>,
    hotkeys: hotkey::Hotkeys,
    /// the panel holds the keyboard for one of its text fields (X11 mode)
    typing: bool,
}

impl Shell for GtkShell {
    fn eval(&self, js: &str) {
        let _ = self.webview.evaluate_script(js);
    }
    fn show(&mut self) {
        if self.x11 {
            place_x11(&self.win, &lock(&self.settings));
        }
        gtk::prelude::WidgetExt::show_all(&self.win);
        self.hotkeys.watch_esc(true);
        if self.shown_at.get().is_none() {
            self.shown_at.set(Some(Instant::now()));
        }
    }
    fn hide(&mut self) {
        self.keyboard(false);
        self.hotkeys.watch_esc(false);
        self.win.hide();
        if !self.drawn.load(SeqCst) {
            self.shown_at.set(None);
        }
    }
    fn visible(&self) -> bool {
        self.win.is_visible()
    }
    fn place(&mut self, ns: &config::Settings) {
        if self.x11 {
            place_x11(&self.win, ns);
        } else {
            let edge = if ns.side == "left" { gtk_layer_shell::Edge::Left } else { gtk_layer_shell::Edge::Right };
            let other = if ns.side == "left" { gtk_layer_shell::Edge::Right } else { gtk_layer_shell::Edge::Left };
            self.win.set_anchor(other, false);
            self.win.set_anchor(edge, true);
            self.win.set_layer_shell_margin(edge, ns.edge_margin);
            self.win.set_layer_shell_margin(gtk_layer_shell::Edge::Top, ns.top_margin);
        }
    }
    fn content_ratio(&mut self, r: f64) {
        self.content = r;
    }
    fn drag_start(&mut self) {
        let ptr = self.win.display().default_seat().and_then(|s| s.pointer());
        let root = gtk::prelude::GtkWindowExt::screen(&self.win).and_then(|s| s.root_window());
        if let (true, Some(ptr), Some(root)) = (self.x11, ptr, root) {
            let (_, x, y, _) = root.device_position(&ptr);
            let (wx, wy) = self.win.position();
            self.drag = Some((x, y, wx, wy));
        }
    }
    fn set_hotkey(&mut self, combo: &keys::Combo) -> Result<String, String> {
        self.hotkeys.set(combo)
    }
    fn keyboard(&mut self, on: bool) {
        // layer-shell mode: the compositor hands the keyboard over on a click by itself
        if !self.x11 || on == self.typing {
            return;
        }
        let Some(seat) = self.win.display().default_seat() else { return };
        if on {
            // while a field of the panel is typed in, the keys go to the panel and not to the game
            let Some(gw) = self.win.window() else { return };
            if let Some(child) = self.win.child() {
                child.grab_focus();
            }
            self.typing = seat.grab(&gw, gtk::gdk::SeatCapabilities::KEYBOARD, true, None, None, None) == gtk::gdk::GrabStatus::Success;
        } else {
            seat.ungrab();
            // at once, not with the next redraw: keys must reach the game again right now
            self.win.display().flush();
            self.typing = false;
        }
    }
    fn read_clip(&mut self, reply: mpsc::Sender<Option<String>>) {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).request_text(move |_, t| {
            let _ = reply.send(t.map(|s| s.to_string()));
        });
    }
    fn quit(&mut self) {
        self.keyboard(false);
        self.hotkeys.release();
        gtk::main_quit();
    }
}

impl GtkShell {
    /// 60 times a second: follow the mouse while the panel is dragged, keep the click-through
    /// area in step with the content.
    fn tick(&mut self) {
        let win = &self.win;
        // moving the panel: it follows the mouse while the left button is held on the grip
        if let Some((px, py, wx, wy)) = self.drag {
            let ptr = win.display().default_seat().and_then(|s| s.pointer());
            let root = gtk::prelude::GtkWindowExt::screen(win).and_then(|s| s.root_window());
            if let (Some(ptr), Some(root)) = (ptr, root) {
                let (_, x, y, mask) = root.device_position(&ptr);
                if mask.contains(gtk::gdk::ModifierType::BUTTON1_MASK) {
                    win.move_(wx + x - px, wy + y - py);
                } else {
                    self.drag = None;
                    // remember the new place as distance from the monitor edges
                    let (nx, ny) = win.position();
                    let (w, _) = win.size();
                    if let Some(g) = win.display().monitor_at_point(nx + w / 2, ny + 10).map(|m| m.geometry()) {
                        let mut s = lock(&self.settings);
                        s.edge_margin = if s.side == "left" { nx - g.x() } else { g.x() + g.width() - nx - w }.max(0);
                        s.top_margin = (ny - g.y()).max(0);
                        config::save(&s);
                        let _ = self.webview.evaluate_script(&format!("window.el && el.settings({}, null)", serde_json::to_string(&*s).unwrap_or_default()));
                    }
                }
            } else {
                self.drag = None;
            }
        }
        // clicks below the panel content go to the game, not to the invisible rest of the window
        if self.x11 && self.content > 0.0 {
            let (w, h) = win.size();
            if self.region_for != (self.content, w as f64) {
                if let Some(gw) = win.window() {
                    let rh = ((self.content * w as f64).ceil() as i32).clamp(60, h.max(60));
                    let r = gtk::cairo::Region::create_rectangle(&gtk::cairo::RectangleInt::new(0, 0, w, rh));
                    gw.input_shape_combine_region(&r, 0, 0);
                    self.region_for = (self.content, w as f64);
                }
            }
        }
    }
}

fn run(first_cmd: Option<String>, x11: bool, restarted: bool) {
    gtk::init().expect("GTK init failed (needs a graphical session)");
    let (tx, rx) = mpsc::channel::<Ui>();
    let sv = Services::new(tx.clone());
    let settings = sv.settings.clone();

    // ---- the panel window ----
    let window = gtk::Window::new(if x11 { gtk::WindowType::Popup } else { gtk::WindowType::Toplevel });
    window.set_title("Exile Lens");
    if x11 {
        window.set_keep_above(true);
        window.set_accept_focus(false);
        window.set_skip_taskbar_hint(true);
        window.set_skip_pager_hint(true);
        window.set_decorated(false);
    } else {
        window.init_layer_shell();
        window.set_layer(gtk_layer_shell::Layer::Overlay);
        window.set_namespace("exile-lens");
        window.set_keyboard_mode(gtk_layer_shell::KeyboardMode::OnDemand);
        let s = lock(&settings);
        let edge = if s.side == "left" { gtk_layer_shell::Edge::Left } else { gtk_layer_shell::Edge::Right };
        window.set_anchor(edge, true);
        window.set_anchor(gtk_layer_shell::Edge::Top, true);
        window.set_layer_shell_margin(edge, s.edge_margin);
        window.set_layer_shell_margin(gtk_layer_shell::Edge::Top, s.top_margin);
    }
    let drawn = Arc::new(AtomicBool::new(false));
    {
        let drawn = drawn.clone();
        window.connect_draw(move |_, _| {
            drawn.store(true, SeqCst);
            glib::Propagation::Proceed
        });
    }
    window.set_default_size(PANEL_W, PANEL_H);
    window.set_app_paintable(true);
    if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&window) {
        if let Some(visual) = screen.rgba_visual() {
            window.set_visual(Some(&visual));
        }
    }

    let ipc_tx = tx.clone();
    let webview = wry::WebViewBuilder::new()
        .with_custom_protocol("el".into(), move |_id, req| {
            let (body, mime) = serve_ui(req.uri().path());
            wry::http::Response::builder().header("Content-Type", mime).body(std::borrow::Cow::Owned(body)).unwrap_or_default()
        })
        .with_url("el://app/index.html")
        .with_transparent(true)
        // the short item sounds play without a click first
        .with_autoplay(true)
        .with_ipc_handler(move |req| {
            let _ = ipc_tx.send(Ui::Command(req.body().clone()));
        })
        .build_gtk(&window)
        .expect("WebView");
    if !x11 {
        // realize once so the first real show is instant
        window.show_all();
        window.hide();
    }

    sv.start_background();
    {
        use ksni::blocking::TrayMethods;
        let tray = Tray { tx: tx.clone() };
        // keep the handle alive for the whole run, the icon disappears with it
        match tray.spawn() {
            Ok(h) => std::mem::forget(h),
            Err(e) => eprintln!("[tray] no tray icon: {e}"),
        }
    }
    if std::env::var_os("EXILE_LENS_QUIET").is_none() && !restarted {
        notify("Exile Lens is running", &format!("Hover an item and press {}. Quit from the tray icon.", crate::core::hotkey_label()));
    }

    // ---- command socket (the global shortcut runs `exile-lens --price-check`) ----
    let _ = std::fs::remove_file(socket_path());
    if let Ok(listener) = UnixListener::bind(socket_path()) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for mut c in listener.incoming().flatten() {
                let mut s = String::new();
                let _ = c.read_to_string(&mut s);
                let _ = tx.send(Ui::Command(json!({"cmd": s.trim()}).to_string()));
            }
        });
    }
    if let Some(c) = first_cmd {
        let _ = tx.send(Ui::Command(json!({"cmd": c}).to_string()));
    }
    if x11 {
        // the game copying an item changes the clipboard owner: we wait for that event instead of
        // guessing a delay, and then read the clipboard exactly once
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).connect_local("owner-change", false, |_| {
            CLIP_EVENTS.fetch_add(1, SeqCst);
            None
        });
    }

    let shown_at: Rc<Cell<Option<Instant>>> = Default::default();
    let mut shell = GtkShell { win: window.clone(), webview, settings: settings.clone(), x11, drawn: drawn.clone(), shown_at: shown_at.clone(), content: 0.0, region_for: (0.0, 0.0), drag: None, hotkeys: hotkey::Hotkeys::new(tx.clone()), typing: false };
    let mut core = Core::new(sv.clone());
    core.apply_hotkey(&mut shell);
    // asked to end (logout, kill): give the key back before leaving
    for sig in [2, 15] {
        let tx = tx.clone();
        glib::source::unix_signal_add_local(sig, move || {
            let _ = tx.send(Ui::Command(json!({"cmd": "shutdown"}).to_string()));
            glib::ControlFlow::Continue
        });
    }
    let forced = std::env::var_os("EXILE_LENS_BACKEND").is_some();
    // a result handed over by the previous instance after a display fallback
    let restore_path = socket_path().with_file_name("exile-lens-restore.json");
    if let Ok(s) = std::fs::read_to_string(&restore_path) {
        let _ = std::fs::remove_file(&restore_path);
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            let tx = tx.clone();
            glib::timeout_add_local_once(Duration::from_millis(1200), move || {
                let _ = tx.send(Ui::Render(v));
            });
        }
    }
    glib::timeout_add_local(Duration::from_millis(16), move || {
        // Self-check: the panel has been showing for 1.5 s but GTK never painted it. Then this
        // display path does not work here: hand the current result over and restart in X11 mode.
        if !x11 && !forced && !drawn.load(SeqCst) && shell.win.is_visible() && shown_at.get().map_or(false, |t| t.elapsed() > Duration::from_millis(1500)) {
            eprintln!("[display] layer-shell panel was never painted, switching to X11 mode");
            if let Some(v) = lock(&sv.last_result).clone() {
                let _ = std::fs::write(&restore_path, v.to_string());
            }
            let mut s = lock(&settings).clone();
            s.display = "x11".into();
            config::save(&s);
            let _ = std::fs::remove_file(socket_path());
            if let Ok(exe) = std::env::current_exe() {
                use std::os::unix::process::CommandExt;
                let err = std::process::Command::new(exe).env("EXILE_LENS_BACKEND", "x11").exec();
                eprintln!("[display] restart failed: {err}");
            }
            shown_at.set(None);
        }
        shell.tick();
        while let Ok(m) = rx.try_recv() {
            core.handle(m, &mut shell);
        }
        glib::ControlFlow::Continue
    });
    gtk::main();
    let _ = std::fs::remove_file(socket_path());
}
