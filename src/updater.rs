//! Self-update from the project's GitHub releases. Only this one repository is ever contacted,
//! the download must match the SHA-256 published with the release, and the old program file is
//! kept until the new one has started.

use crate::core::{lock, Services, Ui};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

pub const REPO_URL: &str = "https://github.com/Destinity13/exile-lens";
const API: &str = "https://api.github.com/repos/Destinity13/exile-lens/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/Destinity13/exile-lens/releases/download/";
#[cfg(windows)]
pub const ASSET: &str = "exile-lens-windows-x64.exe";
#[cfg(not(windows))]
pub const ASSET: &str = "exile-lens-linux-x64";
const MAX_BYTES: u64 = 80 * 1024 * 1024;

#[derive(Clone, Serialize, Default)]
pub struct State {
    /// idle | checking | current | available | downloading | ready | failed
    pub status: String,
    pub latest: String,
    pub note: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static BUSY: Mutex<bool> = Mutex::new(false);

pub fn state() -> State {
    lock(&STATE).clone().unwrap_or_else(|| State { status: "idle".into(), ..Default::default() })
}

fn set(sv: &Services, status: &str, latest: &str, note: &str) {
    *lock(&STATE) = Some(State { status: status.into(), latest: latest.into(), note: note.into() });
    let _ = sv.tx.send(Ui::Command(json!({"cmd": "update-state"}).to_string()));
}

/// "v0.3.1" / "0.3.1-beta" -> (0, 3, 1)
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+', ' ']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>());
    let a = it.next()?.ok()?;
    let b = it.next().unwrap_or(Ok(0)).ok()?;
    let c = it.next().unwrap_or(Ok(0)).ok()?;
    Some((a, b, c))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Finds the expected SHA-256 of `name` in a SHA256SUMS text ("<hex>  <file>" per line).
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut p = l.split_whitespace();
        let (hex, file) = (p.next()?, p.next()?);
        (file.trim_start_matches('*') == name && hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_lowercase())
    })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(120)).user_agent(crate::trade::USER_AGENT).build()
}

/// Developer test only: with EXILE_LENS_DEBUG set, EXILE_LENS_UPDATE_BASE points the updater at
/// a local test server instead of GitHub. Without the debug switch it is ignored.
fn test_base() -> Option<String> {
    std::env::var_os("EXILE_LENS_DEBUG")?;
    std::env::var("EXILE_LENS_UPDATE_BASE").ok().filter(|b| b.starts_with("http://127.0.0.1:"))
}

fn asset_url(release: &Value, name: &str) -> Option<String> {
    let prefix = test_base().unwrap_or_else(|| DOWNLOAD_PREFIX.to_string());
    release["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(name)).and_then(|a| a["browser_download_url"].as_str()).filter(|u| u.starts_with(&prefix)).map(String::from)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let resp = agent().get(url).call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    resp.into_reader().take(MAX_BYTES + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_BYTES {
        return Err("download is larger than expected".into());
    }
    Ok(buf)
}

/// The program file as it was started. Remembered once, because after the swap the running
/// process belongs to the renamed old file and would otherwise point at that.
fn exe_path() -> Result<std::path::PathBuf, String> {
    static EXE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok()).clone().ok_or_else(|| "program file not found".to_string())
}

/// Removes the program file of the previous version (left in place during an update).
pub fn cleanup() {
    if let Ok(exe) = exe_path() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

fn old_path(exe: &std::path::Path) -> std::path::PathBuf {
    let mut n = exe.file_name().map(|s| s.to_os_string()).unwrap_or_default();
    n.push(".old");
    exe.with_file_name(n)
}

/// Checks shortly after the start and then every 6 hours.
pub fn start(sv: Services) {
    cleanup();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(if test_base().is_some() { 3 } else { 20 }));
        loop {
            run(&sv, false);
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

pub fn check_now(sv: Services) {
    std::thread::spawn(move || run(&sv, false));
}

pub fn install_now(sv: Services) {
    std::thread::spawn(move || run(&sv, true));
}

fn run(sv: &Services, force_install: bool) {
    {
        let mut b = lock(&BUSY);
        if *b {
            return;
        }
        *b = true;
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(sv, force_install)));
    if r.is_err() {
        set(sv, "failed", "", "Update check failed");
    }
    *lock(&BUSY) = false;
}

fn check(sv: &Services, force_install: bool) {
    if state().status == "ready" {
        return;
    }
    let current = env!("CARGO_PKG_VERSION");
    set(sv, "checking", "", "");
    let api = test_base().map_or(API.to_string(), |b| format!("{b}/latest.json"));
    let release: Value = match agent().get(&api).set("Accept", "application/vnd.github+json").call() {
        Ok(r) => match r.into_json() {
            Ok(v) => v,
            Err(_) => return set(sv, "failed", "", "Could not read the release list"),
        },
        // no release published yet
        Err(ureq::Error::Status(404, _)) => return set(sv, "current", "", ""),
        Err(_) => return set(sv, "failed", "", "GitHub could not be reached"),
    };
    let tag = release["tag_name"].as_str().unwrap_or("").to_string();
    if !is_newer(&tag, current) {
        return set(sv, "current", &tag, "");
    }
    let auto = lock(&sv.settings).auto_update;
    if !auto && !force_install {
        return set(sv, "available", &tag, "");
    }
    set(sv, "downloading", &tag, "");
    match install(&release) {
        Ok(()) => {
            eprintln!("[update] {tag} installed, restarting when the panel is closed");
            set(sv, "ready", &tag, "");
            let _ = sv.tx.send(Ui::Command(json!({"cmd": "restart"}).to_string()));
        }
        Err(e) => {
            eprintln!("[update] {tag} failed: {e}");
            set(sv, "failed", &tag, &e);
        }
    }
}

fn install(release: &Value) -> Result<(), String> {
    let bin_url = asset_url(release, ASSET).ok_or("This release has no file for this system")?;
    let sums_url = asset_url(release, "SHA256SUMS").ok_or("This release has no checksum file")?;
    let sums = String::from_utf8(download(&sums_url)?).map_err(|_| "checksum file is not text".to_string())?;
    let want = sum_for(&sums, ASSET).ok_or("No checksum for this file")?;
    let bytes = download(&bin_url)?;
    let got = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    if got != want {
        return Err("The download does not match its checksum, nothing was changed".into());
    }
    let exe = exe_path()?;
    let new = exe.with_extension("new");
    std::fs::write(&new, &bytes).map_err(|e| format!("Cannot write into the program folder: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755));
    }
    // a running program file can be renamed on both systems, but not overwritten on Windows
    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Cannot replace the program file: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Cannot replace the program file: {e}"));
    }
    Ok(())
}

/// Starts the freshly installed version. The caller quits right after.
pub fn spawn_new() -> bool {
    if state().status != "ready" {
        return false;
    }
    crate::platform::before_restart();
    match exe_path() {
        Ok(exe) => std::process::Command::new(exe).arg("--after-update").spawn().is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("v0.3.0", "0.2.9"));
        assert!(is_newer("0.10.0", "0.9.5"));
        assert!(is_newer("v1.0.0-beta", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
        assert!(!is_newer("", "0.2.0"));
    }

    #[test]
    fn checksums() {
        let h = "a".repeat(64);
        let sums = format!("{h}  exile-lens-linux-x64\n{}  *exile-lens-windows-x64.exe\nshort  other\n", "B".repeat(64));
        assert_eq!(sum_for(&sums, "exile-lens-linux-x64"), Some(h));
        assert_eq!(sum_for(&sums, "exile-lens-windows-x64.exe"), Some("b".repeat(64)));
        assert_eq!(sum_for(&sums, "other"), None);
        assert_eq!(sum_for(&sums, "missing"), None);
    }

    #[test]
    fn only_own_release_downloads() {
        let rel = json!({"assets": [
            {"name": ASSET, "browser_download_url": "https://evil.example/x"},
            {"name": "SHA256SUMS", "browser_download_url": format!("{DOWNLOAD_PREFIX}v1/SHA256SUMS")}
        ]});
        assert_eq!(asset_url(&rel, ASSET), None);
        assert!(asset_url(&rel, "SHA256SUMS").is_some());
    }
}
