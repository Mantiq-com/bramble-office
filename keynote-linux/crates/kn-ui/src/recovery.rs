//! Crash protection shared by the suite's apps (Letters, Keydeck, Values, Post): every open
//! document's recovery copy, kept in `~/.local/share/<app>/recovery` while it has unsaved
//! changes; copies a run that didn't close left behind, found again at the next launch; and a
//! guard that keeps an error inside a frame from closing the window.
//!
//! Each app knows its own documents: it tells [`Ticker`] when they change, hands [`write`] a
//! function that writes a copy, calls [`discard`] when one is saved or closed, and opens what
//! [`stale`] finds at launch (then [`adopt`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use web_time::{Duration, Instant};

/// Quiet for this long after a change: the recovery copy is written.
pub const IDLE: Duration = Duration::from_secs(2);
/// Changing for this long without a pause: written anyway.
pub const LONGEST: Duration = Duration::from_secs(30);

/// Whether recovery runs: not in unit tests, not in scripted checks unless asked
/// (`<APP>_AUTOSAVE`, e.g. LETTERS_AUTOSAVE).
pub fn enabled(app: &str, automated: bool) -> bool {
    !cfg!(test) && (!automated || std::env::var_os(format!("{}_AUTOSAVE", app.to_uppercase())).is_some())
}

/// The wait after the last change (checks shorten it: `<APP>_AUTOSAVE_IDLE_MS`).
pub fn idle(app: &str) -> Duration {
    std::env::var(format!("{}_AUTOSAVE_IDLE_MS", app.to_uppercase())).ok().and_then(|v| v.parse().ok()).map(Duration::from_millis).unwrap_or(IDLE)
}

pub fn dir(app: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    let d = base.join(app).join("recovery");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn stem(session: u64) -> String {
    format!("{}-{session}", std::process::id())
}

/// When the active document's copy is due.
#[derive(Default)]
pub struct Ticker {
    seen: u64,
    pending: Option<Instant>,
    last_change: Option<Instant>,
    errors: Vec<Instant>,
}

impl Ticker {
    /// Each frame with the app's change counter and whether the document has unsaved changes:
    /// true when its copy should be written now. Asks for a repaint while one is pending.
    pub fn due(&mut self, app: &str, ctx: &egui::Context, version: u64, dirty: bool) -> bool {
        let now = Instant::now();
        if version != self.seen {
            self.seen = version;
            if dirty {
                self.pending.get_or_insert(now);
                self.last_change = Some(now);
            }
        }
        let Some(first) = self.pending else { return false };
        let idle = idle(app);
        if self.last_change.is_none_or(|t| now - t >= idle) || now - first >= LONGEST {
            self.pending = None;
            return true;
        }
        ctx.request_repaint_after(idle);
        false
    }

    /// A copy is pending (a tab about to be left writes it first).
    pub fn take_pending(&mut self) -> bool {
        self.pending.take().is_some()
    }

    /// Time since the last change (an app's autosave into the file waits for a pause).
    pub fn since_change(&self) -> Option<Duration> {
        self.last_change.map(|t| t.elapsed())
    }

    /// An error caught in a frame: true for the first of a run of them (say so once).
    pub fn error(&mut self) -> bool {
        let now = Instant::now();
        self.errors.retain(|t| now - *t < Duration::from_secs(10));
        self.errors.push(now);
        self.errors.len() == 1
    }
}

/// Write document `session`'s copy (file extension `ext`, e.g. "pages", "key") with its note
/// (`name`, its own file `path` if it has one, and app-specific `extra` fields) on a thread:
/// `copy` writes the document to the path it's given.
pub fn write(app: &str, session: u64, ext: &str, name: &str, path: Option<&Path>, extra: &[(&str, String)], copy: impl FnOnce(&Path) -> bool + Send + 'static) {
    let Some(d) = dir(app) else { return };
    let mut note = format!("pid={}\nname={}\npath={}\n", std::process::id(), name.replace('\n', " "), path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    for (k, v) in extra {
        note.push_str(&format!("{k}={}\n", v.replace('\n', " ")));
    }
    let ext = ext.to_string();
    let app = app.to_string();
    std::thread::spawn(move || {
        let st = stem(session);
        let tmp = d.join(format!("{st}.tmp"));
        // (the copy appears whole, by rename; then its note)
        if copy(&tmp) && std::fs::rename(&tmp, d.join(format!("{st}.{ext}"))).is_ok() {
            let _ = std::fs::write(d.join(format!("{st}.txt")), note);
            // a recovered document now has its own copy: the old one goes
            if let Some(c) = take_claim(&app, session) {
                remove_note(&c);
            }
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    });
}

/// Document `session` saved or closed: its copy (and the one it was recovered from) goes.
pub fn discard(app: &str, session: u64) {
    if let Some(c) = take_claim(app, session) {
        remove_note(&c);
    }
    if let Some(d) = dir(app) {
        let st = stem(session);
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.file_stem().is_some_and(|s| s.to_string_lossy() == st) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// The app closing normally (every document saved, or let go with Don't Save): this run's
/// copies, and the ones it recovered, go.
pub fn discard_all(app: &str) {
    CLAIMS.lock().unwrap_or_else(|e| e.into_inner()).retain(|c| {
        if c.0 == app {
            remove_note(&c.2);
        }
        c.0 != app
    });
    let Some(d) = dir(app) else { return };
    let mine = format!("{}-", std::process::id());
    for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&mine) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Copies a crashed run left, opened again: by app, (session now showing it, its note).
static CLAIMS: std::sync::Mutex<Vec<(String, u64, PathBuf)>> = std::sync::Mutex::new(Vec::new());

fn take_claim(app: &str, session: u64) -> Option<PathBuf> {
    let mut c = CLAIMS.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.iter().position(|x| x.0 == app && x.1 == session)?;
    Some(c.remove(i).2)
}

/// A note and its copy (whatever its extension).
fn remove_note(note: &Path) {
    if let (Some(dir), Some(stem)) = (note.parent(), note.file_stem()) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().file_stem() == Some(stem) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// A copy found at launch.
pub struct Found {
    /// The note, renamed to claim it (keep it for [`adopt`]).
    pub note: PathBuf,
    /// The document's copy, to open.
    pub copy: PathBuf,
    pub name: String,
    pub path: Option<PathBuf>,
    pub extra: HashMap<String, String>,
}

fn alive(pid: u32, exe: &str) -> bool {
    std::fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(exe)))
}

/// At launch: the copies runs of this app (executable `exe`) that didn't close left behind,
/// each claimed for this run (two windows starting at once take one each).
pub fn stale(app: &str, exe: &str, ext: &str) -> Vec<Found> {
    let Some(d) = dir(app) else { return Vec::new() };
    let me = std::process::id();
    let mut out = Vec::new();
    for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
        let p = e.path();
        let kind = p.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        // (a note claimed by a run that then closed before keeping a copy of its own)
        let stale_claim = kind.strip_prefix("claim").and_then(|n| n.parse::<u32>().ok()).is_some_and(|pid| pid != me && !alive(pid, exe));
        if kind != "txt" && !stale_claim {
            continue;
        }
        let Ok(note) = std::fs::read_to_string(&p) else { continue };
        let fields: HashMap<String, String> = note.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let pid: u32 = fields.get("pid").and_then(|v| v.parse().ok()).unwrap_or(0);
        if kind == "txt" && (pid == me || alive(pid, exe)) {
            continue;
        }
        let copy = p.with_extension(ext);
        if !copy.exists() {
            let _ = std::fs::remove_file(&p);
            continue;
        }
        let claim = p.with_extension(format!("claim{me}"));
        if std::fs::rename(&p, &claim).is_err() {
            continue;
        }
        let name = fields.get("name").cloned().unwrap_or_default();
        let path = fields.get("path").filter(|s| !s.is_empty()).map(PathBuf::from);
        out.push(Found { note: claim, copy, name, path, extra: fields });
    }
    out
}

/// A found copy this run won't open after all (an app with one document a window opens one
/// and leaves the rest to the next window): back for the next run to find.
pub fn release(f: Found) {
    let _ = std::fs::rename(&f.note, f.note.with_extension("txt"));
}

/// A found copy now open as document `session`: removed once that document has its own copy,
/// is saved or is closed.
pub fn adopt(app: &str, session: u64, f: &Found) {
    CLAIMS.lock().unwrap_or_else(|e| e.into_inner()).push((app.to_string(), session, f.note.clone()));
}

/// Run one frame's work; false when it failed (the app then writes its copy and says so).
pub fn guard(f: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok()
}

/// What an app says after an error it caught.
pub const ERROR_NOTICE: &str = "Something went wrong, but your document is safe: a copy is kept until you save it.";

/// What an app says after opening copies at launch.
pub fn recovered_notice(app_name: &str, n: usize) -> String {
    if n == 1 { format!("{app_name} recovered a document that wasn't saved when it last closed.") } else { format!("{app_name} recovered {n} documents that weren't saved when they last closed.") }
}

/// Checks: `<APP>_TEST_PANIC` makes one frame fail once there are unsaved changes.
pub fn test_panic(app: &str, dirty: bool) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if dirty && std::env::var_os(format!("{}_TEST_PANIC", app.to_uppercase())).is_some() && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        panic!("{}_TEST_PANIC", app.to_uppercase());
    }
}
