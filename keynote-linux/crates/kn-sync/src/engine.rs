//! One sync of the folder: both sides listed, each file compared with the sync base (what was in
//! step last time), then uploads, downloads, trash moves and conflict copies, the base saved after
//! each step so a sync cut short goes on safely next time.
//!
//! | here \ server | unchanged        | changed          | gone                     |
//! |---------------|------------------|------------------|--------------------------|
//! | unchanged     | —                | download         | to the local trash       |
//! | changed       | upload           | keep both        | upload (an edit wins)    |
//! | gone          | to server trash  | download         | forgotten                |
//!
//! A file with no base (first sync, a lost manifest, another account or folder) is never treated
//! as deleted: it is copied to the side that lacks it, and when both have it with different
//! contents both are kept.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sha2::Digest;

use crate::dav::Dav;
use crate::{date, now_secs, parse_date, write_private, Config, Error, Result, Status, APP_FOLDERS};

/// A file changed this recently (seconds) is being written: left for the next sync.
const BUSY_S: f64 = 3.0;
/// Trash (here and on the server) is kept this many days.
const TRASH_DAYS: i64 = 30;
/// With more files than this in the base, a side that has none of them stops the sync.
const GUARD_FILES: usize = 3;
/// Folders that are one document (Keydeck/Pages/Numbers packages): synced as a unit.
pub const PACKAGES: &[&str] = &["key", "pages", "numbers", "nmbtemplate", "kth"];
/// The server's trash and the suite's own files there.
const TRASH: &str = ".bramble-trash";
const META: &str = ".bramble-sync";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    File,
    Package,
}

/// What was in step at the last sync.
#[derive(Clone, Debug, PartialEq)]
struct Base {
    kind: Kind,
    /// the local file's size and modification time (ns), to skip hashing unchanged files
    size: u64,
    mtime: u64,
    /// its content hash ("" when it changed while it was sent: hashed again next time)
    hash: String,
    /// the server's ETag (a package: a fingerprint of its files' ETags)
    etag: String,
}

#[derive(Clone, Debug)]
struct Local {
    kind: Kind,
    size: u64,
    mtime: u64,
    busy: bool,
    /// a package's files (paths inside it)
    files: Vec<String>,
}

#[derive(Clone, Debug)]
struct Remote {
    kind: Kind,
    etag: String,
    /// a package's files (paths inside it)
    files: Vec<String>,
}

/// What a sync did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub uploaded: usize,
    pub downloaded: usize,
    /// files changed on both sides: both versions kept
    pub conflicts: usize,
    /// deleted on the server: moved to the local trash
    pub trashed_here: usize,
    /// deleted here: moved to the server's trash
    pub trashed_server: usize,
    /// being written right now: left for the next sync
    pub waiting: usize,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        let mut add = |n: usize, one: &str, many: &str| {
            if n > 0 {
                parts.push(if n == 1 { one.replace('#', "1") } else { many.replace('#', &n.to_string()) });
            }
        };
        add(self.uploaded, "1 sent", "# sent");
        add(self.downloaded, "1 received", "# received");
        add(self.conflicts, "1 conflict (both kept)", "# conflicts (both kept)");
        add(self.trashed_here, "1 moved to the trash here", "# moved to the trash here");
        add(self.trashed_server, "1 moved to the server’s trash", "# moved to the server’s trash");
        add(self.waiting, "1 being written, next time", "# being written, next time");
        if parts.is_empty() { "Up to date".into() } else { parts.join(", ") }
    }

    /// Whether files in the folder changed here (an open file list may want reading again).
    pub fn changed_here(&self) -> bool {
        self.downloaded + self.conflicts + self.trashed_here > 0
    }
}

// ------------------------------------------------------------------ names

/// Left out of the sync: hidden files, temp, lock and partial files.
pub(crate) fn skipped(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    name.starts_with('.')
        || name.starts_with("~$")
        || name.ends_with('~')
        || (name.starts_with('#') && name.ends_with('#'))
        || [".tmp", ".temp", ".part", ".partial", ".crdownload", ".swp", ".tmp-package", ".bramble-part", ".lock", ".lck"].iter().any(|e| l.ends_with(e))
        || l == "thumbs.db"
        || l == "desktop.ini"
}

fn is_package(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && PACKAGES.iter().any(|p| p.eq_ignore_ascii_case(ext)))
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

fn split(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

fn local_path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// "Report (conflict from laptop 2026-11-17 14.05).pages"
fn conflict_name(rel: &str, who: &str, secs: f64, n: usize) -> String {
    let (dir, name) = split(rel);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let who: String = who.chars().map(|c| if c.is_alphanumeric() || " -_'".contains(c) { c } else { '-' }).collect();
    let t = secs.rem_euclid(86_400.0) as u64;
    let more = if n > 1 { format!(" {n}") } else { String::new() };
    join(dir, &format!("{stem} (conflict from {} {} {:02}.{:02}{more}){ext}", who.trim(), date(secs), t / 3600, t / 60 % 60))
}

// ------------------------------------------------------------------ the local side

fn mtime_ns(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos() as u64).unwrap_or(0)
}

fn busy(mtime: u64, now: f64) -> bool {
    (now - mtime as f64 / 1e9).abs() < BUSY_S
}

/// The files in a package folder (paths inside it, sorted), their total size and newest time.
fn package_files(dir: &Path) -> std::io::Result<(Vec<String>, u64, u64)> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>, size: &mut u64, newest: &mut u64) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let Ok(name) = e.file_name().into_string() else { continue };
            if skipped(&name) {
                continue;
            }
            let m = std::fs::symlink_metadata(e.path())?;
            *newest = (*newest).max(mtime_ns(&m));
            if m.is_dir() {
                walk(&e.path(), &join(rel, &name), out, size, newest)?;
            } else if m.is_file() {
                *size += m.len();
                out.push(join(rel, &name));
            }
        }
        Ok(())
    }
    let (mut out, mut size, mut newest) = (Vec::new(), 0, 0);
    walk(dir, "", &mut out, &mut size, &mut newest)?;
    out.sort();
    Ok((out, size, newest))
}

/// A file's or package's (size, time) as it is now.
fn signature(p: &Path, kind: Kind) -> Option<(u64, u64)> {
    let m = std::fs::symlink_metadata(p).ok()?;
    match kind {
        Kind::File if m.is_file() => Some((m.len(), mtime_ns(&m))),
        Kind::Package if m.is_dir() => package_files(p).ok().map(|(_, s, t)| (s, t.max(mtime_ns(&m)))),
        _ => None,
    }
}

/// The files under `root`'s `start` (a path in it; "" for all of it), keyed by their paths in `root`.
fn scan_local(root: &Path, start: &str, now: f64) -> Result<BTreeMap<String, Local>> {
    fn walk(dir: &Path, rel: &str, now: f64, out: &mut BTreeMap<String, Local>) -> Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let Ok(name) = e.file_name().into_string() else { continue };
            if skipped(&name) {
                continue;
            }
            let m = std::fs::symlink_metadata(e.path())?;
            let r = join(rel, &name);
            if m.is_dir() && is_package(&name) {
                let (files, size, newest) = package_files(&e.path())?;
                let mtime = newest.max(mtime_ns(&m));
                out.insert(r, Local { kind: Kind::Package, size, mtime, busy: busy(mtime, now), files });
            } else if m.is_dir() {
                walk(&e.path(), &r, now, out)?;
            } else if m.is_file() {
                let mtime = mtime_ns(&m);
                out.insert(r, Local { kind: Kind::File, size: m.len(), mtime, busy: busy(mtime, now), files: Vec::new() });
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(&local_path(root, start), start, now, &mut out)?;
    Ok(out)
}

fn sha_file(p: &Path) -> std::io::Result<sha2::digest::Output<sha2::Sha256>> {
    let mut f = std::fs::File::open(p)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// The content hash of a file, or of a package (its files' paths and hashes).
fn hash_of(p: &Path, kind: Kind) -> Result<String> {
    Ok(match kind {
        Kind::File => hex(&sha_file(p)?),
        Kind::Package => {
            let (files, _, _) = package_files(p)?;
            let mut h = sha2::Sha256::new();
            for f in files {
                h.update(f.as_bytes());
                h.update([0]);
                h.update(sha_file(&local_path(p, &f))?);
                h.update(b"\n");
            }
            hex(&h.finalize())
        }
    })
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(from)?.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

/// Moved (renamed; across disks copied, then the original removed once the copy is whole).
fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_tree(from, to)?;
    let is_dir = std::fs::symlink_metadata(from)?.is_dir();
    let whole = if is_dir { package_files(from)?.1 == package_files(to)?.1 } else { std::fs::metadata(from)?.len() == std::fs::metadata(to)?.len() };
    if !whole {
        return Err(std::io::Error::other(format!("copying {} didn’t complete", from.display())));
    }
    if is_dir { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) }
}

/// A free name: `p`, else "name 2.ext", "name 3.ext"…
fn free(p: PathBuf) -> PathBuf {
    if std::fs::symlink_metadata(&p).is_err() {
        return p;
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    (2..).map(|n| p.with_file_name(format!("{stem} {n}{ext}"))).find(|q| std::fs::symlink_metadata(q).is_err()).unwrap()
}

// ------------------------------------------------------------------ lock, manifest, log

pub(crate) fn lock(data: &Path) -> Result<std::fs::File> {
    std::fs::create_dir_all(data)?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(data.join("sync.lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(std::fs::TryLockError::WouldBlock) => Err(Error::Busy),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

fn manifest_path(data: &Path, cfg: &Config) -> PathBuf {
    let key = format!("{}\n{}\n{}\n{}", cfg.url.trim().trim_end_matches('/'), cfg.user.trim(), cfg.remote(), cfg.local_folder.to_string_lossy());
    data.join(format!("manifest-{}.json", &hex(&sha2::Sha256::digest(key.as_bytes()))[..16]))
}

fn load_manifest(p: &Path) -> BTreeMap<String, Base> {
    let Some(j) = std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return BTreeMap::new() };
    let mut out = BTreeMap::new();
    for (k, v) in j.get("files").and_then(|f| f.as_object()).into_iter().flatten() {
        let s = |n: &str| v.get(n).and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let u = |n: &str| v.get(n).and_then(|x| x.as_u64()).unwrap_or(0);
        let kind = if s("kind") == "package" { Kind::Package } else { Kind::File };
        out.insert(k.clone(), Base { kind, size: u("size"), mtime: u("mtime"), hash: s("hash"), etag: s("etag") });
    }
    out
}

fn save_manifest(p: &Path, m: &BTreeMap<String, Base>) -> Result<()> {
    let files: serde_json::Map<String, Value> = m
        .iter()
        .map(|(k, b)| (k.clone(), json!({"kind": if b.kind == Kind::Package { "package" } else { "file" }, "size": b.size, "mtime": b.mtime, "hash": b.hash, "etag": b.etag})))
        .collect();
    write_private(p, json!({"v": 1, "files": files}).to_string().as_bytes())
}

fn log(data: &Path, what: &str, rel: &str) {
    let now = now_secs();
    let t = now.rem_euclid(86_400.0) as u64;
    let line = format!("{} {:02}:{:02}:{:02} UTC  {what:<13} {rel}\n", date(now), t / 3600, t / 60 % 60, t % 60);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::log_path(data)) {
        let _ = std::io::Write::write_all(&mut f, line.as_bytes());
    }
}

// ------------------------------------------------------------------ the sync

/// Sync `cfg`'s folder, with the manifest, status, log and trash in `data`; `device` names this
/// computer in conflict copies. Busy: another app on this computer is syncing.
pub fn sync_with(cfg: &Config, data: &Path, device: &str) -> Result<Report> {
    finish(data, run(cfg, data, device, None, &BTreeSet::new()))
}

/// One app's folder alone (the Android apps, each with only its own): `<cfg.local_folder>/<app>`
/// with `<server folder>/<app>`, the same paths, manifest keys and server trash as a computer
/// syncing the whole folder. `hold`: documents open in the app (paths in its folder), never
/// replaced or moved to the trash under it: when the server has a newer version, both are kept
/// (as when both sides changed it), and one deleted on the server is sent again.
pub fn sync_app(cfg: &Config, app: &str, data: &Path, device: &str, hold: &[PathBuf]) -> Result<Report> {
    let app = app.trim_matches('/');
    let dir = cfg.local_folder.join(app);
    let hold = hold.iter().filter_map(|p| p.strip_prefix(&dir).ok()).map(|r| join(app, &r.to_string_lossy().replace('\\', "/"))).collect();
    finish(data, run(cfg, data, device, Some(app), &hold))
}

/// The outcome kept for Settings (a sync that found another app syncing leaves it alone).
fn finish(data: &Path, r: Result<Report>) -> Result<Report> {
    match &r {
        Ok(rep) => Status { last_sync: Some(now_secs()), summary: rep.summary(), failed: false }.save(data),
        Err(Error::Busy) => {}
        Err(e) => {
            log(data, "stopped", &e.to_string());
            Status { last_sync: Some(now_secs()), summary: e.to_string(), failed: true }.save(data);
        }
    }
    r
}

struct Run<'a> {
    dav: Dav,
    root: String,
    local: PathBuf,
    data: &'a Path,
    device: &'a str,
    manifest: PathBuf,
    base: BTreeMap<String, Base>,
    remote: BTreeMap<String, Remote>,
    report: Report,
    /// server folders known to be there
    made: HashSet<String>,
    /// who last sent each file (for naming conflict copies)
    authors: HashMap<String, String>,
    authors_changed: bool,
    now: f64,
    /// files open in the app: never replaced or trashed (sync_app)
    hold: BTreeSet<String>,
}

/// `scope`: one app's folder alone (sync_app); None: the whole folder.
fn run(cfg: &Config, data: &Path, device: &str, scope: Option<&str>, hold: &BTreeSet<String>) -> Result<Report> {
    if !cfg.ready() {
        return Err(Error::Stopped("Fill in the server address and user name.".into()));
    }
    let _lock = lock(data)?;
    let manifest = manifest_path(data, cfg);
    let mut base = load_manifest(&manifest);
    if let Some(s) = scope {
        // (only this app's files are this sync's business)
        let pre = format!("{s}/");
        base.retain(|k, _| k.starts_with(&pre));
    }
    let folders: Vec<&str> = match scope {
        Some(s) => vec![s],
        None => APP_FOLDERS.to_vec(),
    };
    let local = cfg.local_folder.clone();
    if !local.is_dir() {
        if !base.is_empty() {
            return Err(Error::Stopped(format!("The synced folder {} is missing, so nothing was synced. Put it back, or choose the folder in Settings.", local.display())));
        }
        std::fs::create_dir_all(&local)?;
    }
    for a in &folders {
        std::fs::create_dir_all(local.join(a))?;
    }
    let dav = Dav::new(&cfg.url, &cfg.user, &cfg.password);
    let root = cfg.remote();
    let mut run = Run { dav, root, local, data, device, manifest, base, remote: BTreeMap::new(), report: Report::default(), made: HashSet::new(), authors: HashMap::new(), authors_changed: false, now: now_secs(), hold: hold.clone() };
    let start = scope.unwrap_or("");
    let top = if start.is_empty() { run.root.clone() } else { join(&run.root, start) };
    match run.scan_remote(start)? {
        Some(r) => run.remote = r,
        None if !run.base.is_empty() => return Err(Error::Stopped(format!("The folder “{top}” is missing on the server, so nothing was synced."))),
        None => run.dav.make_folders(&top)?,
    }
    run.made.insert(run.root.clone());
    for a in &folders {
        run.ensure_folder(a)?;
    }
    let locals = scan_local(&run.local, start, run.now)?;

    // a side that lost every file it had last time: never taken as "delete them all"
    if run.base.len() > GUARD_FILES {
        let here = run.base.keys().filter(|k| locals.contains_key(*k)).count();
        let there = run.base.keys().filter(|k| run.remote.contains_key(*k)).count();
        if here == 0 && there > 0 {
            return Err(Error::Stopped(format!("None of the {} synced files are in {} any more, so nothing was synced or deleted. If the folder was moved or emptied by mistake, put the files back.", run.base.len(), run.local.display())));
        }
        if there == 0 && here > 0 {
            return Err(Error::Stopped(format!("None of the {} synced files are on the server any more, so nothing was synced or deleted. Check the server folder “{}”.", run.base.len(), run.root)));
        }
    }
    run.load_authors();

    let all: BTreeSet<String> = locals.keys().chain(run.remote.keys()).chain(run.base.keys()).cloned().collect();
    for rel in all {
        let l = locals.get(&rel).cloned();
        let r = run.remote.get(&rel).cloned();
        let b = run.base.get(&rel).cloned();
        // (being written: left for the next sync; a file just downloaded, as the base has it, isn't)
        if l.as_ref().is_some_and(|l| l.busy && b.as_ref().is_none_or(|b| (b.size, b.mtime) != (l.size, l.mtime))) {
            run.report.waiting += 1;
            continue;
        }
        match (l, r) {
            (Some(l), Some(r)) => {
                if l.kind != r.kind {
                    log(run.data, "skipped", &format!("{rel} (a folder on one side, a file on the other)"));
                    continue;
                }
                let lh = run.local_hash(&rel, &l, b.as_ref())?;
                match b {
                    Some(b) => match (lh != b.hash, r.etag != b.etag) {
                        (false, false) => {
                            if (l.size, l.mtime) != (b.size, b.mtime) {
                                run.base.insert(rel.clone(), Base { size: l.size, mtime: l.mtime, ..b });
                                run.save()?;
                            }
                        }
                        (true, false) => run.upload(&rel, &l, Some(&r.etag), lh)?,
                        // (open in the app: the server's version kept beside it)
                        (false, true) if run.hold.contains(&rel) => run.both(&rel, &l, &r, lh)?,
                        (false, true) => run.download(&rel, Some((&l, lh)), &r)?,
                        (true, true) => run.both(&rel, &l, &r, lh)?,
                    },
                    None => run.both(&rel, &l, &r, lh)?,
                }
            }
            (Some(l), None) => {
                let lh = run.local_hash(&rel, &l, b.as_ref())?;
                match b {
                    // deleted on the server, unchanged here: to the local trash (unless it's open)
                    Some(b) if b.hash == lh && !run.hold.contains(&rel) => run.trash_here(&rel, &l)?,
                    // new here, or changed here (an edit wins over a deletion)
                    _ => run.upload(&rel, &l, None, lh)?,
                }
            }
            (None, Some(r)) => match b {
                // deleted here, unchanged on the server: to the server's trash
                Some(b) if b.etag == r.etag => run.trash_server(&rel, &r)?,
                _ => run.download(&rel, None, &r)?,
            },
            (None, None) => {
                if run.base.remove(&rel).is_some() {
                    run.save()?;
                }
            }
        }
    }
    run.save_authors()?;
    run.purge_trash();
    Ok(run.report)
}

impl Run<'_> {
    fn rp(&self, rel: &str) -> String {
        join(&self.root, rel)
    }

    fn save(&self) -> Result<()> {
        save_manifest(&self.manifest, &self.base)
    }

    fn ensure_folder(&mut self, rel_dir: &str) -> Result<()> {
        let mut done = String::new();
        for part in rel_dir.split('/').filter(|p| !p.is_empty()) {
            done = join(&done, part);
            let full = self.rp(&done);
            if self.made.insert(full.clone()) {
                self.dav.mkcol(&full)?;
            }
        }
        Ok(())
    }

    /// The server's files under `start` (a folder in the root; "" for all of it), keyed by
    /// their paths in the root. None: that folder isn't there.
    fn scan_remote(&self, start: &str) -> Result<Option<BTreeMap<String, Remote>>> {
        let top = if start.is_empty() { self.dav.list(&self.root)? } else { self.dav.list(&self.rp(start))? };
        let Some(top) = top else { return Ok(None) };
        let mut out = BTreeMap::new();
        let mut stack = vec![(start.to_string(), top)];
        while let Some((dir, entries)) = stack.pop() {
            for e in entries {
                if skipped(&e.name) {
                    continue;
                }
                let rel = join(&dir, &e.name);
                if e.dir && is_package(&e.name) {
                    // (a folder that can't be listed stops the sync: never taken as empty)
                    let (files, etag) = self.package_tree(&rel)?.ok_or_else(|| gone(&rel))?;
                    out.insert(rel, Remote { kind: Kind::Package, etag, files });
                } else if e.dir {
                    let sub = self.dav.list(&self.rp(&rel))?.ok_or_else(|| gone(&rel))?;
                    stack.push((rel, sub));
                } else {
                    out.insert(rel, Remote { kind: Kind::File, etag: e.etag, files: Vec::new() });
                }
            }
        }
        Ok(Some(out))
    }

    /// A package on the server: its files (paths inside it) and a fingerprint of their ETags.
    fn package_tree(&self, rel: &str) -> Result<Option<(Vec<String>, String)>> {
        let Some(top) = self.dav.list(&self.rp(rel))? else { return Ok(None) };
        let mut files = Vec::new();
        let mut stack = vec![(String::new(), top)];
        while let Some((dir, entries)) = stack.pop() {
            for e in entries {
                if skipped(&e.name) {
                    continue;
                }
                let inner = join(&dir, &e.name);
                if e.dir {
                    let sub = self.dav.list(&self.rp(&join(rel, &inner)))?.ok_or_else(|| gone(&join(rel, &inner)))?;
                    stack.push((inner.clone(), sub));
                } else {
                    files.push((inner, e.etag, e.size));
                }
            }
        }
        files.sort();
        let mut h = sha2::Sha256::new();
        for (f, etag, size) in &files {
            h.update(format!("{f}\0{etag}\0{size}\n").as_bytes());
        }
        Ok(Some((files.into_iter().map(|f| f.0).collect(), format!("pkg:{}", hex(&h.finalize())))))
    }

    /// What's on the server at `rel` now (its ETag or package fingerprint; None: nothing).
    fn remote_now(&self, rel: &str, kind: Kind) -> Result<Option<String>> {
        let Some(e) = self.dav.stat(&self.rp(rel))? else { return Ok(None) };
        match (kind, e.dir) {
            (Kind::File, false) => Ok(Some(e.etag)),
            (Kind::Package, true) => Ok(self.package_tree(rel)?.map(|t| t.1)),
            // something else under that name: never written over
            _ => Ok(Some(format!("other:{}", e.etag))),
        }
    }

    fn local_hash(&self, rel: &str, l: &Local, b: Option<&Base>) -> Result<String> {
        if let Some(b) = b.filter(|b| b.kind == l.kind && b.size == l.size && b.mtime == l.mtime && !b.hash.is_empty()) {
            return Ok(b.hash.clone());
        }
        hash_of(&local_path(&self.local, rel), l.kind)
    }

    /// Send `rel` (to a hidden temp name, then moved into place once whole). `expect`: what the
    /// server had when we looked (None: nothing); when that changed meanwhile, it's left for the
    /// next sync rather than written over.
    fn upload(&mut self, rel: &str, l: &Local, expect: Option<&str>, lh: String) -> Result<()> {
        let path = local_path(&self.local, rel);
        let (dir, name) = split(rel);
        self.ensure_folder(dir)?;
        let tmp = self.rp(&join(dir, &format!(".{name}.bramble-up-{}", std::process::id())));
        let sent = (|| -> Result<()> {
            match l.kind {
                Kind::File => self.dav.put_file(&tmp, &path),
                Kind::Package => {
                    self.dav.mkcol(&tmp)?;
                    let mut made = HashSet::new();
                    for f in &l.files {
                        let (fdir, _) = split(f);
                        let mut done = String::new();
                        for part in fdir.split('/').filter(|p| !p.is_empty()) {
                            done = join(&done, part);
                            if made.insert(done.clone()) {
                                self.dav.mkcol(&format!("{tmp}/{done}"))?;
                            }
                        }
                        self.dav.put_file(&format!("{tmp}/{f}"), &local_path(&path, f))?;
                    }
                    Ok(())
                }
            }
        })();
        if let Err(e) = sent {
            let _ = self.dav.delete(&tmp);
            return Err(e);
        }
        if self.remote_now(rel, l.kind)?.as_deref() != expect {
            let _ = self.dav.delete(&tmp);
            log(self.data, "skipped", &format!("{rel} (changed on the server meanwhile; next sync)"));
            return Ok(());
        }
        let status = self.dav.mv(&tmp, &self.rp(rel), true)?;
        if !(200..300).contains(&status) {
            let _ = self.dav.delete(&tmp);
            return Err(Error::Network(format!("Putting {rel} in place on the server failed ({status}).")));
        }
        let etag = self.remote_now(rel, l.kind)?.unwrap_or_default();
        // (changed while it was sent: hashed again, and sent again, next time)
        let still = signature(&path, l.kind) == Some((l.size, l.mtime));
        self.base.insert(rel.to_string(), Base { kind: l.kind, size: l.size, mtime: l.mtime, hash: if still { lh } else { String::new() }, etag: etag.clone() });
        self.save()?;
        self.remote.insert(rel.to_string(), Remote { kind: l.kind, etag, files: l.files.clone() });
        self.authors.insert(rel.to_string(), self.device.to_string());
        self.authors_changed = true;
        self.report.uploaded += 1;
        log(self.data, "upload", rel);
        Ok(())
    }

    /// The server's `rel` read into a hidden temp file (or folder) next to where it goes. None:
    /// it went from the server meanwhile.
    fn fetch(&self, rel: &str, r: &Remote) -> Result<Option<PathBuf>> {
        let path = local_path(&self.local, rel);
        let dir = path.parent().unwrap_or(&self.local).to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!(".{}.bramble-part", split(rel).1));
        if let Ok(m) = std::fs::symlink_metadata(&tmp) {
            // (our own, from a download cut short)
            if m.is_dir() { std::fs::remove_dir_all(&tmp)? } else { std::fs::remove_file(&tmp)? }
        }
        let got = (|| -> Result<bool> {
            match r.kind {
                Kind::File => self.dav.get_to(&self.rp(rel), &tmp),
                Kind::Package => {
                    std::fs::create_dir_all(&tmp)?;
                    for f in &r.files {
                        let to = local_path(&tmp, f);
                        if let Some(d) = to.parent() {
                            std::fs::create_dir_all(d)?;
                        }
                        if !self.dav.get_to(&format!("{}/{f}", self.rp(rel)), &to)? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
            }
        })();
        match got {
            Ok(true) => Ok(Some(tmp)),
            other => {
                let _ = if tmp.is_dir() { std::fs::remove_dir_all(&tmp) } else { std::fs::remove_file(&tmp) };
                other.map(|_| None)
            }
        }
    }

    /// Bring the server's `rel` here. `here`: the local version (unchanged since the last sync)
    /// it replaces, which goes to the local trash.
    fn download(&mut self, rel: &str, here: Option<(&Local, String)>, r: &Remote) -> Result<()> {
        let Some(tmp) = self.fetch(rel, r)? else { return Ok(()) };
        let th = hash_of(&tmp, r.kind)?;
        let path = local_path(&self.local, rel);
        if let Some((l, lh)) = &here {
            if *lh == th {
                // (the same: nothing to bring)
                remove(&tmp)?;
                self.base.insert(rel.to_string(), Base { kind: l.kind, size: l.size, mtime: l.mtime, hash: th, etag: r.etag.clone() });
                return self.save();
            }
        }
        let unchanged = match &here {
            Some((l, _)) => signature(&path, l.kind) == Some((l.size, l.mtime)),
            None => std::fs::symlink_metadata(&path).is_err(),
        };
        if !unchanged {
            // written here while it came: both kept
            let c = self.conflict_target(rel, &self.author(rel));
            move_path(&tmp, &local_path(&self.local, &c))?;
            self.report.conflicts += 1;
            log(self.data, "conflict", &format!("{rel} (the server’s version kept as {c})"));
            return Ok(());
        }
        if here.is_some() {
            let to = self.trash_slot(rel);
            move_path(&path, &to)?;
            log(self.data, "replaced", &format!("{rel} (old version in the local trash)"));
        }
        std::fs::rename(&tmp, &path)?;
        let (size, mtime) = signature(&path, r.kind).unwrap_or_default();
        self.base.insert(rel.to_string(), Base { kind: r.kind, size, mtime, hash: th, etag: r.etag.clone() });
        self.save()?;
        self.report.downloaded += 1;
        log(self.data, "download", rel);
        Ok(())
    }

    /// Changed on both sides (or new on both): the same is fine; otherwise ours keeps the name and
    /// the server's version is kept next to it as a conflict copy, on both sides.
    fn both(&mut self, rel: &str, l: &Local, r: &Remote, lh: String) -> Result<()> {
        let Some(tmp) = self.fetch(rel, r)? else { return Ok(()) };
        let th = hash_of(&tmp, r.kind)?;
        if th == lh {
            remove(&tmp)?;
            self.base.insert(rel.to_string(), Base { kind: l.kind, size: l.size, mtime: l.mtime, hash: lh, etag: r.etag.clone() });
            return self.save();
        }
        let c = self.conflict_target(rel, &self.author(rel));
        let cpath = local_path(&self.local, &c);
        move_path(&tmp, &cpath)?;
        self.report.conflicts += 1;
        log(self.data, "conflict", &format!("{rel} (the server’s version kept as {c})"));
        let (size, mtime) = signature(&cpath, r.kind).unwrap_or_default();
        let files = if r.kind == Kind::Package { package_files(&cpath)?.0 } else { Vec::new() };
        let copy = Local { kind: r.kind, size, mtime, busy: false, files };
        self.upload(&c, &copy, None, th)?;
        self.upload(rel, l, Some(&r.etag), lh)
    }

    /// Who last sent `rel` ("another device" when unknown).
    fn author(&self, rel: &str) -> String {
        self.authors.get(rel).filter(|a| a.as_str() != self.device).cloned().unwrap_or_else(|| "another device".into())
    }

    /// A conflict-copy name free on both sides.
    fn conflict_target(&self, rel: &str, who: &str) -> String {
        (1..)
            .map(|n| conflict_name(rel, who, self.now, n))
            .find(|c| !self.remote.contains_key(c) && !self.base.contains_key(c) && std::fs::symlink_metadata(local_path(&self.local, c)).is_err())
            .unwrap()
    }

    /// Where `rel` goes in the local trash today.
    fn trash_slot(&self, rel: &str) -> PathBuf {
        free(local_path(&self.data.join("trash").join(date(self.now)), rel))
    }

    /// Deleted on the server, unchanged here: moved to the local trash.
    fn trash_here(&mut self, rel: &str, l: &Local) -> Result<()> {
        let path = local_path(&self.local, rel);
        if signature(&path, l.kind) != Some((l.size, l.mtime)) {
            return Ok(());
        }
        let to = self.trash_slot(rel);
        move_path(&path, &to)?;
        self.base.remove(rel);
        self.save()?;
        self.report.trashed_here += 1;
        log(self.data, "trash-here", &format!("{rel} (deleted on the server; kept in {})", to.display()));
        Ok(())
    }

    /// Deleted here, unchanged on the server: moved to the server's trash.
    fn trash_server(&mut self, rel: &str, r: &Remote) -> Result<()> {
        if self.remote_now(rel, r.kind)?.as_deref() != Some(r.etag.as_str()) {
            return Ok(());
        }
        let (dir, name) = split(rel);
        let day = join(TRASH, &date(self.now));
        self.ensure_folder(&join(&day, dir))?;
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.to_string(), String::new()),
        };
        for n in 1..=50 {
            let to = join(&join(&day, dir), &if n == 1 { name.to_string() } else { format!("{stem} {n}{ext}") });
            match self.dav.mv(&self.rp(rel), &self.rp(&to), false)? {
                200..=299 => {
                    self.base.remove(rel);
                    self.save()?;
                    self.authors.remove(rel);
                    self.authors_changed = true;
                    self.report.trashed_server += 1;
                    log(self.data, "trash-server", &format!("{rel} (deleted here; kept in {to} on the server)"));
                    return Ok(());
                }
                412 => continue,
                s => return Err(Error::Network(format!("Moving {rel} to the server’s trash failed ({s})."))),
            }
        }
        Err(Error::Network(format!("Moving {rel} to the server’s trash failed (no free name).")))
    }

    fn load_authors(&mut self) {
        if let Ok(Some(b)) = self.dav.get(&self.rp(&join(META, "authors.json"))) {
            if let Ok(Value::Object(m)) = serde_json::from_slice::<Value>(&b) {
                self.authors = m.into_iter().filter_map(|(k, v)| v.as_str().map(|v| (k, v.to_string()))).collect();
            }
        }
    }

    fn save_authors(&mut self) -> Result<()> {
        if !self.authors_changed {
            return Ok(());
        }
        self.ensure_folder(META)?;
        let m: serde_json::Map<String, Value> = self.authors.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
        self.dav.put(&self.rp(&join(META, "authors.json")), Value::Object(m).to_string().as_bytes())
    }

    /// Trash older than 30 days, here and on the server, purged (only date-named folders in it).
    fn purge_trash(&self) {
        let today = (self.now / 86_400.0).floor() as i64;
        let old = |name: &str| parse_date(name).is_some_and(|d| today - d > TRASH_DAYS);
        if let Ok(Some(days)) = self.dav.list(&self.rp(TRASH)) {
            for e in days.into_iter().filter(|e| e.dir && old(&e.name)) {
                if self.dav.delete(&self.rp(&join(TRASH, &e.name))).is_ok() {
                    log(self.data, "purged", &format!("{TRASH}/{} on the server", e.name));
                }
            }
        }
        if let Ok(days) = std::fs::read_dir(self.data.join("trash")) {
            for e in days.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if old(&name) && std::fs::remove_dir_all(e.path()).is_ok() {
                    log(self.data, "purged", &format!("trash/{name} here"));
                }
            }
        }
    }
}

/// A server folder that vanished while it was being listed.
fn gone(rel: &str) -> Error {
    Error::Network(format!("The server’s folder {rel} changed while it was being read; sync will try again."))
}

fn remove(p: &Path) -> std::io::Result<()> {
    if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }
}

// ------------------------------------------------------------------ changing the folder

/// What [`move_folder`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    pub moved: usize,
    /// names that were already in the new folder: left where they were
    pub left: Vec<String>,
}

/// Move the synced folder's contents from `from` to `to` (Settings' Change…). Nothing is written
/// over: a name the new folder already has stays in the old folder. Folders are merged.
pub fn move_folder(from: &Path, to: &Path) -> Result<Moved> {
    if to.starts_with(from) || from.starts_with(to) {
        return Err(Error::Stopped("The new folder can’t be inside the old one (or the other way round).".into()));
    }
    std::fs::create_dir_all(to)?;
    let mut out = Moved::default();
    fn walk(from: &Path, to: &Path, rel: &str, out: &mut Moved) -> Result<()> {
        let Ok(rd) = std::fs::read_dir(from) else { return Ok(()) };
        for e in rd.flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            if name.ends_with(".bramble-part") || name.contains(".bramble-up-") {
                continue;
            }
            let src = e.path();
            let dst = to.join(&name);
            let is_dir = std::fs::symlink_metadata(&src)?.is_dir();
            match std::fs::symlink_metadata(&dst) {
                Err(_) => {
                    move_path(&src, &dst)?;
                    out.moved += 1;
                }
                Ok(m) if is_dir && m.is_dir() && !is_package(&name) => {
                    walk(&src, &dst, &join(rel, &name), out)?;
                    // (emptied: the old folder's own copy of it goes too)
                    let _ = std::fs::remove_dir(&src);
                }
                Ok(_) => out.left.push(join(rel, &name)),
            }
        }
        Ok(())
    }
    walk(from, to, "", &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(skipped(".hidden") && skipped("~$doc.docx") && skipped("a.pages.tmp") && skipped("x.tmp-package") && skipped(".a.bramble-part") && skipped("doc~"));
        assert!(!skipped("Report.pages") && !skipped("Budget.numbers") && !skipped("talk.key"));
        assert!(is_package("talk.key") && is_package("A.Pages") && !is_package("notes.txt") && !is_package(".key"));
        let secs = 1_795_000_000.0 + 3600.0 * 2.0;
        assert_eq!(conflict_name("Letters/Report.pages", "laptop", secs, 1), format!("Letters/Report (conflict from laptop {} {:02}.{:02}).pages", date(secs), (secs as u64 % 86_400) / 3600, (secs as u64 / 60) % 60));
        assert!(conflict_name("README", "a/b", secs, 2).starts_with("README (conflict from a-b "));
        assert!(conflict_name("README", "a/b", secs, 2).ends_with(" 2)"));
    }

    #[test]
    fn summaries() {
        assert_eq!(Report::default().summary(), "Up to date");
        assert_eq!(Report { uploaded: 2, downloaded: 1, ..Default::default() }.summary(), "2 sent, 1 received");
    }
}
