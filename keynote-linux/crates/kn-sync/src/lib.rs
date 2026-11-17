//! The suite's synced folder: one ordinary folder per device (`~/Documents/Bramble`, with
//! `Letters/`, `Values/` and `Keydeck/` in it) kept in step with a folder on a WebDAV server
//! (default `Bramble`), like iCloud Drive next to "On My Mac". Everything outside it stays local.
//!
//! * The account is entered once for the suite: `sync.json` in the suite's config folder
//!   (`~/.config/bramble-office/`), readable by the user only, as Notes keeps its account.
//! * What was in step at the last sync (size, time, content hash, the server's ETag) is kept per
//!   file in a manifest in the data folder (`~/.local/share/bramble-office/`), one per account and
//!   folder pair; files are only treated as deleted when they were in it.
//! * Nothing is ever erased: a file deleted here goes to the server's `.bramble-trash/<date>/`; one
//!   deleted on the server, or replaced by a newer version, goes to the local `trash/<date>/` in
//!   the data folder; both kept 30 days. When both sides changed a file, both are kept (the other
//!   version as "Name (conflict from <device> <date>).ext").
//! * Uploads go to a hidden temp name and are then moved into place; downloads are written to a
//!   hidden temp file and renamed. Package documents (.key/.pages/.numbers folders) sync as one.
//! * One sync at a time on this computer (a lock file shared by all the apps); every transfer,
//!   trash move and conflict is written to `sync.log`.
//!
//! No UI here (kn-ui's `sync` feature draws Settings' Sync section), so the Android apps can use
//! it through their Rust bridges ([`app_call`]: each syncs only its own app's folder).

mod bridge;
mod dav;
mod engine;

use std::path::{Path, PathBuf};

pub use bridge::app_call;
pub use dav::use_system_certificates;
pub use engine::{move_folder, sync_app, sync_with, Moved, Report, PACKAGES};

/// The apps' own subfolders of the synced folder.
pub const APP_FOLDERS: [&str; 3] = ["Letters", "Values", "Keydeck"];

/// The default folder on the server.
pub const DEFAULT_REMOTE: &str = "Bramble";

/// Ready-made WebDAV addresses (the user fills in their part), as Notes has them.
pub const PRESETS: &[(&str, &str)] = &[
    ("Nextcloud", "https://YOUR-SERVER/remote.php/dav/files/YOUR-USERNAME"),
    ("Koofr", "https://app.koofr.net/dav/Koofr"),
    ("NAS (Synology)", "https://YOUR-NAS:5006/YOUR-SHARED-FOLDER"),
    ("NAS (QNAP)", "https://YOUR-NAS/webdav/YOUR-SHARED-FOLDER"),
];

#[derive(Debug)]
pub enum Error {
    Network(String),
    Io(std::io::Error),
    /// a safety check stopped the sync (nothing was changed)
    Stopped(String),
    /// another app on this computer is syncing the folder right now
    Busy,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Network(s) | Error::Stopped(s) => write!(f, "{s}"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Busy => write!(f, "Another Bramble app is syncing the folder."),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

// ------------------------------------------------------------------ where things are

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// `BRAMBLE_SYNC_HOME` puts the config and the data in one folder (tests, scripted snapshots), so
/// they never touch the real account.
fn override_dir() -> Option<PathBuf> {
    std::env::var_os("BRAMBLE_SYNC_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The suite's config folder (sync.json, shared by all the apps).
pub fn config_dir() -> PathBuf {
    if let Some(d) = override_dir() {
        return d;
    }
    let base = if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(x)
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home().join("Library").join("Application Support")
    } else {
        home().join(".config")
    };
    base.join("bramble-office")
}

/// The suite's data folder (manifests, status, log, the local trash).
pub fn data_dir() -> PathBuf {
    if let Some(d) = override_dir() {
        return d;
    }
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        return config_dir();
    }
    let base = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".local").join("share"));
    base.join("bramble-office")
}

/// The user's Documents folder (Linux: XDG_DOCUMENTS_DIR from user-dirs.dirs).
pub fn documents_dir() -> PathBuf {
    let home = home();
    if cfg!(all(unix, not(target_os = "macos"))) {
        let conf = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
        if let Ok(text) = std::fs::read_to_string(conf.join("user-dirs.dirs")) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("XDG_DOCUMENTS_DIR=") {
                    let v = v.trim().trim_matches('"');
                    let p = match v.strip_prefix("$HOME") {
                        Some(rest) => home.join(rest.trim_start_matches('/')),
                        None => PathBuf::from(v),
                    };
                    if p.is_absolute() && p != home {
                        return p;
                    }
                }
            }
        }
    }
    home.join("Documents")
}

/// The default synced folder: Documents/Bramble.
pub fn default_local_folder() -> PathBuf {
    documents_dir().join("Bramble")
}

/// This computer's name (for conflict copies).
pub fn device_name() -> String {
    let pick = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    std::env::var("BRAMBLE_DEVICE")
        .ok()
        .and_then(pick)
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().and_then(pick))
        .or_else(|| std::env::var("COMPUTERNAME").ok().and_then(pick))
        .or_else(|| std::env::var("HOSTNAME").ok().and_then(pick))
        .unwrap_or_else(|| "this device".into())
}

// ------------------------------------------------------------------ the account

/// The suite's sync account and folders (one for all the apps).
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub on: bool,
    pub url: String,
    pub user: String,
    pub password: String,
    /// the folder on the server
    pub remote_folder: String,
    /// the synced folder on this computer
    pub local_folder: PathBuf,
}

impl Default for Config {
    fn default() -> Config {
        Config { on: false, url: String::new(), user: String::new(), password: String::new(), remote_folder: DEFAULT_REMOTE.into(), local_folder: default_local_folder() }
    }
}

impl Config {
    pub fn ready(&self) -> bool {
        !self.url.trim().is_empty() && !self.user.trim().is_empty()
    }

    pub fn path() -> PathBuf {
        config_dir().join("sync.json")
    }

    pub fn load() -> Config {
        Config::load_from(&Config::path())
    }

    pub fn load_from(path: &Path) -> Config {
        let d = Config::default();
        let Some(j) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return d };
        let s = |k: &str| j.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        Config {
            on: j.get("on").and_then(|v| v.as_bool()).unwrap_or(false),
            url: s("url"),
            user: s("user"),
            password: s("password"),
            remote_folder: Some(s("remote_folder")).filter(|f| !f.trim().is_empty()).unwrap_or(d.remote_folder),
            local_folder: Some(s("local_folder")).filter(|f| !f.trim().is_empty()).map(PathBuf::from).unwrap_or(d.local_folder),
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Config::path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        let j = serde_json::json!({"on": self.on, "url": self.url, "user": self.user, "password": self.password, "remote_folder": self.remote_folder, "local_folder": self.local_folder.to_string_lossy()});
        write_private(path, j.to_string().as_bytes())
    }

    /// The server folder, without slashes.
    pub fn remote(&self) -> String {
        let f = self.remote_folder.trim().trim_matches('/');
        if f.is_empty() { DEFAULT_REMOTE.into() } else { f.to_string() }
    }

    /// Whether `path` is inside the synced folder (while sync is on).
    pub fn is_synced(&self, path: &Path) -> bool {
        self.on && self.ready() && inside(path, &self.local_folder)
    }
}

/// Whether `path` is `folder` or inside it (compared as written, then with links resolved).
pub fn inside(path: &Path, folder: &Path) -> bool {
    if path.starts_with(folder) {
        return true;
    }
    match (std::fs::canonicalize(folder), path.parent().and_then(|p| std::fs::canonicalize(p).ok())) {
        (Ok(f), Some(p)) => p.join(path.file_name().unwrap_or_default()).starts_with(f),
        _ => false,
    }
}

/// Written whole (a temp file renamed into place), readable by the user only.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    std::io::Write::write_all(&mut f, bytes)?;
    f.sync_all()?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

// ------------------------------------------------------------------ status

/// What happened last (for Settings): `status.json` in the data folder, shared by the apps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// seconds since 1970 of the last sync that finished (or failed)
    pub last_sync: Option<f64>,
    /// "Up to date", "2 sent, 1 received", or the error
    pub summary: String,
    pub failed: bool,
}

impl Status {
    pub fn load(data: &Path) -> Status {
        let Some(j) = std::fs::read(data.join("status.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return Status::default() };
        Status { last_sync: j.get("last").and_then(|v| v.as_f64()), summary: j.get("summary").and_then(|v| v.as_str()).unwrap_or_default().into(), failed: j.get("failed").and_then(|v| v.as_bool()).unwrap_or(false) }
    }

    pub(crate) fn save(&self, data: &Path) {
        let _ = write_private(&data.join("status.json"), serde_json::json!({"last": self.last_sync, "summary": self.summary, "failed": self.failed}).to_string().as_bytes());
    }
}

/// The log of every transfer, trash move and conflict (names only).
pub fn log_path(data: &Path) -> PathBuf {
    data.join("sync.log")
}

/// Sync with the suite's own folders (the shell runs it on a worker thread).
pub fn sync_now(cfg: &Config) -> Result<Report> {
    sync_with(cfg, &data_dir(), &device_name())
}

/// Try the address and sign-in (the server folder is made when missing); None when fine.
pub fn test_connection(cfg: &Config) -> Option<String> {
    if !cfg.ready() {
        return Some("Fill in the address and user name.".into());
    }
    let d = dav::Dav::new(&cfg.url, &cfg.user, &cfg.password);
    d.make_folders(&cfg.remote()).and_then(|_| d.list(&cfg.remote())).err().map(|e| e.to_string())
}

/// Hold the sync lock (as a sync does): None when another app holds it. Dropped: released.
pub fn try_lock(data: &Path) -> Option<std::fs::File> {
    engine::lock(data).ok()
}

// ------------------------------------------------------------------ dates

pub(crate) fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// (year, month, day) of `days` since 1970-01-01 (UTC).
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Days since 1970-01-01 of a date.
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = i64::from((m + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// "2026-11-17" for `secs` since 1970 (UTC).
pub(crate) fn date(secs: f64) -> String {
    let (y, m, d) = civil((secs / 86_400.0).floor() as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970 of a "2026-11-17" folder name.
pub(crate) fn parse_date(s: &str) -> Option<i64> {
    let mut it = s.split('-');
    let (y, m, d) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    (it.next().is_none() && s.len() == 10 && (1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_go_both_ways() {
        assert_eq!(date(0.0), "1970-01-01");
        assert_eq!(date(1_795_000_000.0), "2026-11-18");
        for d in [0, 59, 60, 365, 10_000, 20_774] {
            let (y, m, dd) = civil(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(parse_date("2026-11-17"), Some(days_from_civil(2026, 11, 17)));
        assert_eq!(parse_date("notes"), None);
    }

    #[test]
    fn the_account_is_kept_private() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/kn-sync-unit").join(format!("cfg-{}", std::process::id()));
        let p = dir.join("sync.json");
        let c = Config { on: true, url: "https://x/dav".into(), user: "u".into(), password: "p".into(), remote_folder: "/Bramble/".into(), local_folder: PathBuf::from("/tmp/B") };
        c.save_to(&p).unwrap();
        assert_eq!(Config::load_from(&p), c);
        assert_eq!(c.remote(), "Bramble");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&p).unwrap().permissions()) & 0o777, 0o600);
        assert!(c.is_synced(Path::new("/tmp/B/Letters/a.pages")));
        assert!(!c.is_synced(Path::new("/tmp/Other/a.pages")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
