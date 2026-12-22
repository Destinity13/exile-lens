//! Windows: a borderless always-on-top window that never takes the focus from the game, the
//! global hotkey Alt+E, SendInput for the copy shortcut and a tray icon to quit.

use crate::core::{lock, panel_scale, serve_ui, Core, Services, Shell, Ui, NO_ITEM, PANEL_H, PANEL_W};
use crate::{config, keys, parser};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde_json::json;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::WindowBuilder;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::TrayIconBuilder;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, GetMonitorInfoW, MonitorFromPoint, SetWindowRgn, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_MENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, IsWindow, SetForegroundWindow, GetWindowRect, IsWindowVisible, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn main(cmd: Option<String>) {
    if cmd.as_deref() == Some("after-update") {
        // the previous version is just closing
        std::thread::sleep(Duration::from_millis(1500));
    }
    log_to_file();
    // never run two instances
    unsafe {
        let name = wide("Local\\ExileLensSingleInstance");
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }
    run();
}

/// A windowed program has no console: messages go to run.log next to the settings.
fn log_to_file() {
    use std::os::windows::io::IntoRawHandle;
    let dir = config::dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("run.log");
    if std::fs::metadata(&path).map_or(false, |m| m.len() > 1_000_000) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        unsafe {
            SetStdHandle(STD_ERROR_HANDLE, f.into_raw_handle() as _);
        }
    }
}

pub fn warm_up() -> Result<(), String> {
    Ok(())
}

/// Can the copy shortcut be sent to the game? (status list)
pub fn input_state() -> (bool, String) {
    (true, "keyboard input ready".into())
}

/// System and display path, without anything personal (diagnostics)
pub fn describe() -> String {
    "Windows, panel as a topmost window (WebView2)".into()
}

/// The key combination in the form the Windows hotkey registration wants.
fn to_hotkey(c: &keys::Combo) -> Option<HotKey> {
    const LETTERS: [Code; 26] = [
        Code::KeyA, Code::KeyB, Code::KeyC, Code::KeyD, Code::KeyE, Code::KeyF, Code::KeyG, Code::KeyH, Code::KeyI, Code::KeyJ, Code::KeyK, Code::KeyL, Code::KeyM,
        Code::KeyN, Code::KeyO, Code::KeyP, Code::KeyQ, Code::KeyR, Code::KeyS, Code::KeyT, Code::KeyU, Code::KeyV, Code::KeyW, Code::KeyX, Code::KeyY, Code::KeyZ,
    ];
    const DIGITS: [Code; 10] = [Code::Digit0, Code::Digit1, Code::Digit2, Code::Digit3, Code::Digit4, Code::Digit5, Code::Digit6, Code::Digit7, Code::Digit8, Code::Digit9];
    const F: [Code; 12] = [Code::F1, Code::F2, Code::F3, Code::F4, Code::F5, Code::F6, Code::F7, Code::F8, Code::F9, Code::F10, Code::F11, Code::F12];
    let code = match c.f_number() {
        Some(n) => *F.get((n as usize).checked_sub(1)?)?,
        None => {
            let b = *c.key.as_bytes().first()?;
            if b.is_ascii_digit() { DIGITS[(b - b'0') as usize] } else { *LETTERS.get(b.checked_sub(b'A')? as usize)? }
        }
    };
    let mut m = Modifiers::empty();
    for (on, flag) in [(c.ctrl, Modifiers::CONTROL), (c.alt, Modifiers::ALT), (c.shift, Modifiers::SHIFT), (c.meta, Modifiers::SUPER)] {
        if on {
            m |= flag;
        }
    }
    Some(HotKey::new(if m.is_empty() { None } else { Some(m) }, code))
}

pub fn before_restart() {}

pub fn open_url(u: &str) {
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", u]).spawn();
}

pub fn get_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

pub fn clipboard_fallback() -> Option<String> {
    None
}

pub fn set_clipboard(t: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(t.to_string());
    }
}

/// A Windows notification (price alerts, trade whispers, the start message).
pub fn notify(title: &str, body: &str) {
    let (t, b) = (title.to_string(), body.to_string());
    // showing a toast can take a moment: never on the window's thread
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new().appname("Exile Lens").summary(&t).body(&b).show();
    });
}

fn key(vk: u16, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(vk as u32, 0) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } } }
}

fn send(keys: &[INPUT]) {
    unsafe {
        SendInput(keys.len() as u32, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

/// The only place where keys are sent: Ctrl(+Alt)+C, once.
fn copy_item(advanced: bool) {
    const VK_C: u16 = 0x43;
    let mut down = vec![key(VK_CONTROL, false)];
    if advanced {
        down.push(key(VK_MENU, false));
    }
    send(&down);
    std::thread::sleep(Duration::from_millis(12));
    send(&[key(VK_C, false)]);
    std::thread::sleep(Duration::from_millis(18));
    send(&[key(VK_C, true)]);
    std::thread::sleep(Duration::from_millis(8));
    // Alt stays as the user holds it (it is part of the hotkey); only what we pressed is released
    let alt_held_by_user = unsafe { GetAsyncKeyState(VK_MENU as i32) } as u16 & 0x8000 != 0;
    let mut up = Vec::new();
    if advanced && !alt_held_by_user {
        up.push(key(VK_MENU, true));
    }
    up.push(key(VK_CONTROL, true));
    send(&up);
}

/// Step 1 of a price check: exactly one copy in the game and exactly one clipboard read. The
/// clipboard sequence number tells us the moment the game has put the item text there.
pub fn read_item(settings: &Mutex<config::Settings>, _tx: &mpsc::Sender<Ui>, debug: bool) -> Result<parser::Item, String> {
    let advanced = lock(settings).advanced_copy;
    let before = unsafe { GetClipboardSequenceNumber() };
    if !debug {
        copy_item(advanced);
    }
    let start = Instant::now();
    while unsafe { GetClipboardSequenceNumber() } == before {
        if start.elapsed() > Duration::from_millis(600) {
            return Err(NO_ITEM.to_string());
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    std::thread::sleep(Duration::from_millis(15));
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let text = cb.get_text().ok().filter(|t| t.contains("Rarity:")).ok_or(NO_ITEM.to_string())?;
    parser::parse(&text).ok_or("Could not read this item".to_string())
}

struct WinShell {
    hwnd: HWND,
    window: tao::window::Window,
    webview: wry::WebView,
    settings: Arc<Mutex<config::Settings>>,
    content: f64,
    drag: Option<(i32, i32, i32, i32)>,
    quit: bool,
    tx: mpsc::Sender<Ui>,
    hotkeys: Option<GlobalHotKeyManager>,
    hotkey: Option<HotKey>,
    /// the window that had the keyboard before a field of the panel took it
    prev_fg: HWND,
    typing: bool,
    esc_down: bool,
}

fn monitor_at_cursor() -> RECT {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        mi.rcMonitor
    }
}

impl WinShell {
    fn rect(&self) -> RECT {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe {
            GetWindowRect(self.hwnd, &mut r);
        }
        r
    }

    fn position(&mut self, s: &config::Settings) {
        let g = monitor_at_cursor();
        let (gw, gh) = (g.right - g.left, g.bottom - g.top);
        if gw <= 0 || gh <= 0 {
            return;
        }
        // the panel must always fit on the monitor, whatever size is set
        let mut k = panel_scale(s, self.window.scale_factor());
        k = k.min((gh - 20) as f64 / 420.0).min((gw - 20) as f64 / PANEL_W as f64).max(0.5);
        let w = (PANEL_W as f64 * k).round() as i32;
        let top = s.top_margin.clamp(0, (gh - (420.0 * k) as i32 - 10).max(0));
        let h = ((PANEL_H as f64 * k).round() as i32).min(gh - top - 10).max(300);
        let x = if s.side == "left" { g.left + s.edge_margin } else { g.right - s.edge_margin - w };
        let x = x.clamp(g.left, (g.right - w).max(g.left));
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, g.top + top, w, h, SWP_NOACTIVATE);
        }
        self.fill();
        self.clip();
    }

    /// The page always covers the whole inside of the window.
    fn fill(&self) {
        let mut c = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe {
            GetClientRect(self.hwnd, &mut c);
        }
        if c.right > 0 && c.bottom > 0 {
            let _ = self.webview.set_bounds(wry::Rect {
                position: wry::dpi::PhysicalPosition::new(0, 0).into(),
                size: wry::dpi::PhysicalSize::new(c.right as u32, c.bottom as u32).into(),
            });
        }
    }

    /// Only the part with content exists as a window: below it the game gets every click.
    fn clip(&self) {
        if self.content <= 0.0 {
            return;
        }
        let r = self.rect();
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let rh = ((self.content * w as f64).ceil() as i32).clamp(60, h.max(60));
        unsafe {
            SetWindowRgn(self.hwnd, CreateRectRgn(0, 0, w, rh), 1);
        }
    }

    fn tick(&mut self) {
        // Esc in the game closes the panel. The key state is only looked at while the panel is
        // open, and the game gets the key as always.
        if self.visible() {
            let down = unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } as u16 & 0x8000 != 0;
            if down && !self.esc_down {
                let _ = self.tx.send(Ui::Command(json!({"cmd": "esc"}).to_string()));
            }
            self.esc_down = down;
        }
        let Some((px, py, wx, wy)) = self.drag else { return };
        let mut p = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut p);
        }
        if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } as u16 & 0x8000 != 0 {
            unsafe {
                SetWindowPos(self.hwnd, HWND_TOPMOST, wx + p.x - px, wy + p.y - py, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE);
            }
        } else {
            self.drag = None;
            // remember the new place as distance from the monitor edges
            let r = self.rect();
            let g = monitor_at_cursor();
            let mut s = lock(&self.settings);
            s.edge_margin = if s.side == "left" { r.left - g.left } else { g.right - r.right }.max(0);
            s.top_margin = (r.top - g.top).max(0);
            config::save(&s);
            let _ = self.webview.evaluate_script(&format!("window.el && el.settings({}, null)", serde_json::to_string(&*s).unwrap_or_default()));
        }
    }
}

impl Shell for WinShell {
    fn eval(&self, js: &str) {
        let _ = self.webview.evaluate_script(js);
    }
    fn show(&mut self) {
        if !self.visible() {
            let s = lock(&self.settings).clone();
            self.position(&s);
        }
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }
    fn hide(&mut self) {
        self.keyboard(false);
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }
    fn place(&mut self, s: &config::Settings) {
        self.position(s);
    }
    fn content_ratio(&mut self, r: f64) {
        self.content = r;
        self.clip();
    }
    fn drag_start(&mut self) {
        let mut p = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut p);
        }
        let r = self.rect();
        self.drag = Some((p.x, p.y, r.left, r.top));
    }
    fn set_hotkey(&mut self, c: &keys::Combo) -> Result<String, String> {
        let Some(m) = &self.hotkeys else { return Err("Windows did not allow this program to register hotkeys".into()) };
        let hk = to_hotkey(c).ok_or_else(|| format!("{} cannot be used as a hotkey", c.label()))?;
        if let Some(old) = self.hotkey.take() {
            let _ = m.unregister(old);
        }
        match m.register(hk) {
            Ok(()) => {
                self.hotkey = Some(hk);
                Ok("Windows hotkey".into())
            }
            Err(_) => Err(format!("{} is already used by another program. Pick another key.", c.label())),
        }
    }
    fn keyboard(&mut self, on: bool) {
        if on == self.typing {
            return;
        }
        self.typing = on;
        unsafe {
            if on {
                // typing in a field of the panel: the panel takes the keyboard for that time
                self.prev_fg = GetForegroundWindow();
                SetForegroundWindow(self.hwnd);
                let _ = self.webview.focus();
            } else if !self.prev_fg.is_null() && IsWindow(self.prev_fg) != 0 {
                // done: the game has the keyboard again
                SetForegroundWindow(self.prev_fg);
            }
        }
    }
    fn read_clip(&mut self, reply: mpsc::Sender<Option<String>>) {
        let _ = reply.send(get_clipboard());
    }
    fn quit(&mut self) {
        self.quit = true;
    }
}

/// A small brass diamond on dark, drawn here so no image file has to ship.
fn tray_image() -> tray_icon::Icon {
    let n = 32i32;
    let mut px = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let d = (x - n / 2).abs() + (y - n / 2).abs();
            let c: [u8; 4] = if d <= 9 { [226, 196, 138, 255] } else if d <= 13 { [184, 148, 90, 255] } else if d <= 15 { [20, 16, 12, 255] } else { [0, 0, 0, 0] };
            px.extend_from_slice(&c);
        }
    }
    tray_icon::Icon::from_rgba(px, n as u32, n as u32).expect("icon")
}

fn run() {
    let event_loop = EventLoopBuilder::<Ui>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let (tx, rx) = mpsc::channel::<Ui>();
    std::thread::spawn(move || {
        for m in rx {
            if proxy.send_event(m).is_err() {
                break;
            }
        }
    });
    let sv = Services::new(tx.clone());

    let window = WindowBuilder::new()
        .with_title("Exile Lens")
        .with_decorations(false)
        .with_always_on_top(true)
        .with_skip_taskbar(true)
        .with_resizable(false)
        .with_focused(false)
        .with_visible(false)
        .with_inner_size(tao::dpi::PhysicalSize::new(PANEL_W, PANEL_H))
        .build(&event_loop)
        .expect("window");
    let hwnd = window.hwnd() as HWND;
    unsafe {
        // clicking the panel must never take the keyboard away from the game
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize);
        // a plain popup: no resize frame, so the window is exactly as large as the page
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_CLIPCHILDREN) as isize);
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED);
    }
    let ipc_tx = tx.clone();
    let webview = wry::WebViewBuilder::new()
        .with_custom_protocol("el".into(), move |_id, req| {
            let (body, mime) = serve_ui(req.uri().path());
            wry::http::Response::builder().header("Content-Type", mime).body(std::borrow::Cow::Owned(body)).unwrap_or_default()
        })
        // on Windows a custom scheme is reached as http://<scheme>.<host>/
        .with_url("http://el.app/index.html")
        // the window is exactly the panel, so it is simply dark (no see-through parts)
        .with_background_color((14, 12, 10, 255))
        // the short item sounds play without a click first
        .with_autoplay(true)
        .with_ipc_handler(move |req| {
            let _ = ipc_tx.send(Ui::Command(req.body().clone()));
        })
        .build(&window);
    let webview = match webview {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[start] WebView2 is not available: {e}");
            open_url("https://developer.microsoft.com/microsoft-edge/webview2/");
            return;
        }
    };

    // ---- the hotkey: handled once per press; which key it is comes from the settings ----
    let hotkeys = GlobalHotKeyManager::new().ok();
    {
        let tx = tx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            // Windows reports press and release, so a held key is exactly one check
            let cmd = if e.state == HotKeyState::Pressed { json!({"cmd": "price-check", "src": "key"}) } else { json!({"cmd": "key-up"}) };
            let _ = tx.send(Ui::Command(cmd.to_string()));
        }));
    }

    // ---- tray icon: the way to open the panel and to quit ----
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &MenuItem::with_id("toggle", "Show or hide panel", true, None),
        &MenuItem::with_id("update-check", "Check for updates", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("quit", "Quit Exile Lens", true, None),
    ]);
    let _tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip(format!("Exile Lens: {} over an item", crate::core::hotkey_label())).with_icon(tray_image()).build().ok();
    {
        let tx = tx.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let _ = tx.send(Ui::Command(json!({"cmd": e.id.0}).to_string()));
        }));
    }

    sv.start_background();
    // show the panel once at the start, so it is clear that the program runs
    let _ = tx.send(Ui::Command(json!({"cmd": "show"}).to_string()));
    if std::env::var_os("EXILE_LENS_SMOKE_ITEM").is_none() {
        notify("Exile Lens is running", &format!("Hover an item and press {}. Quit from the tray icon.", crate::core::hotkey_label()));
    }
    // automatic start test (used by the build server): rate one item from a file, then quit
    if let Some(item) = std::env::var_os("EXILE_LENS_SMOKE_ITEM") {
        let tx = tx.clone();
        let item = item.to_string_lossy().to_string();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            let _ = tx.send(Ui::Command(json!({"cmd": format!("test-item:{item}")}).to_string()));
            std::thread::sleep(Duration::from_secs(22));
            let _ = tx.send(Ui::Command(json!({"cmd": "quit"}).to_string()));
        });
    }

    let mut shell = WinShell { hwnd, window, webview, settings: sv.settings.clone(), content: 0.0, drag: None, quit: false, tx: tx.clone(), hotkeys, hotkey: None, prev_fg: std::ptr::null_mut(), typing: false, esc_down: false };
    let mut core = Core::new(sv);
    core.apply_hotkey(&mut shell);
    event_loop.run(move |event, _, control_flow| {
        match event {
            Event::UserEvent(m) => core.handle(m, &mut shell),
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::MainEventsCleared => shell.tick(),
            _ => {}
        }
        *control_flow = if shell.quit {
            ControlFlow::Exit
        } else if shell.drag.is_some() {
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16))
        } else if shell.visible() {
            // open panel: look at the Esc key a few times a second
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50))
        } else {
            ControlFlow::Wait
        };
    });
}
