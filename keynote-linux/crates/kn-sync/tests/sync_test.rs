//! The synced folder: two computers kept in step through a WebDAV server (a small one run here,
//! in memory, as Notes' sync tests do), and every safety rule checked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kn_sync::{Config, Error, Report};

/// A WebDAV server in memory: PUT, GET, DELETE, MKCOL, MOVE, PROPFIND (depth 0 and 1), ETags,
/// Basic auth.
struct Dav {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    dirs: Mutex<HashSet<String>>,
    /// PUTs after this many fail (500)
    fail_after: Mutex<Option<usize>>,
    puts: Mutex<usize>,
    /// MOVEs seen
    moves: Mutex<usize>,
}

fn etag(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b {
        h = (h ^ u64::from(*x)).wrapping_mul(0x100000001b3);
    }
    format!("\"{h:x}-{}\"", b.len())
}

fn decode(p: &str) -> String {
    let b = p.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push(u8::from_str_radix(&p[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn parent(p: &str) -> String {
    p.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default()
}

fn enc(p: &str) -> String {
    p.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29")
}

impl Dav {
    fn start() -> (Arc<Dav>, String) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/dav", l.local_addr().unwrap());
        let d = Arc::new(Dav { files: Mutex::default(), dirs: Mutex::new(["/dav".to_string()].into()), fail_after: Mutex::default(), puts: Mutex::default(), moves: Mutex::default() });
        let srv = d.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let srv = srv.clone();
                std::thread::spawn(move || srv.serve(s));
            }
        });
        (d, url)
    }

    fn serve(&self, s: TcpStream) {
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut w = s;
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let mut parts = line.split_whitespace();
            let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let mut body = vec![0; headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0)];
            if headers.get("transfer-encoding").is_some_and(|t| t.eq_ignore_ascii_case("chunked")) {
                body = Vec::new();
                loop {
                    let mut size = String::new();
                    r.read_line(&mut size).unwrap();
                    let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
                    let mut chunk = vec![0; n + 2];
                    r.read_exact(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    body.extend_from_slice(&chunk[..n]);
                }
            } else {
                r.read_exact(&mut body).unwrap();
            }
            let path = decode(target.trim_end_matches('/'));
            let (status, extra, out) = if headers.get("authorization").map(String::as_str) != Some("Basic dXNlcjpzZWNyZXQ=") {
                ("401 Unauthorized", String::new(), Vec::new())
            } else {
                self.handle(&method, &path, &headers, body)
            };
            let resp = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}\r\n", out.len());
            if w.write_all(resp.as_bytes()).is_err() || w.write_all(&out).is_err() {
                return;
            }
        }
    }

    fn handle(&self, method: &str, path: &str, headers: &HashMap<String, String>, body: Vec<u8>) -> (&'static str, String, Vec<u8>) {
        match method {
            "MKCOL" => {
                let mut dirs = self.dirs.lock().unwrap();
                if dirs.contains(path) || self.files.lock().unwrap().contains_key(path) {
                    ("405 Method Not Allowed", String::new(), Vec::new())
                } else if !dirs.contains(&parent(path)) {
                    ("409 Conflict", String::new(), Vec::new())
                } else {
                    dirs.insert(path.to_string());
                    ("201 Created", String::new(), Vec::new())
                }
            }
            "PUT" => {
                let mut n = self.puts.lock().unwrap();
                *n += 1;
                if self.fail_after.lock().unwrap().is_some_and(|f| *n > f) {
                    return ("500 Internal Server Error", String::new(), Vec::new());
                }
                if !self.dirs.lock().unwrap().contains(&parent(path)) {
                    return ("409 Conflict", String::new(), Vec::new());
                }
                let e = etag(&body);
                self.files.lock().unwrap().insert(path.to_string(), body);
                ("201 Created", format!("ETag: {e}\r\n"), Vec::new())
            }
            "GET" => match self.files.lock().unwrap().get(path) {
                Some(b) => ("200 OK", format!("ETag: {}\r\n", etag(b)), b.clone()),
                None => ("404 Not Found", String::new(), Vec::new()),
            },
            "DELETE" => {
                let mut files = self.files.lock().unwrap();
                let mut dirs = self.dirs.lock().unwrap();
                let pre = format!("{path}/");
                let had = files.remove(path).is_some() | dirs.remove(path);
                files.retain(|k, _| !k.starts_with(&pre));
                dirs.retain(|k| !k.starts_with(&pre));
                if had { ("204 No Content", String::new(), Vec::new()) } else { ("404 Not Found", String::new(), Vec::new()) }
            }
            "MOVE" => {
                *self.moves.lock().unwrap() += 1;
                let dest = headers.get("destination").cloned().unwrap_or_default();
                let dest = decode(dest.split_once("://").map(|(_, r)| &r[r.find('/').unwrap_or(r.len())..]).unwrap_or(&dest).trim_end_matches('/'));
                let overwrite = headers.get("overwrite").map(String::as_str) != Some("F");
                let mut files = self.files.lock().unwrap();
                let mut dirs = self.dirs.lock().unwrap();
                let exists = |files: &BTreeMap<String, Vec<u8>>, dirs: &HashSet<String>, p: &str| files.contains_key(p) || dirs.contains(p);
                if !exists(&files, &dirs, path) {
                    return ("404 Not Found", String::new(), Vec::new());
                }
                if !dirs.contains(&parent(&dest)) {
                    return ("409 Conflict", String::new(), Vec::new());
                }
                let there = exists(&files, &dirs, &dest);
                if there && !overwrite {
                    return ("412 Precondition Failed", String::new(), Vec::new());
                }
                // (written over: the destination goes first, as RFC 4918 says)
                let dpre = format!("{dest}/");
                files.remove(&dest);
                dirs.remove(&dest);
                files.retain(|k, _| !k.starts_with(&dpre));
                dirs.retain(|k| !k.starts_with(&dpre));
                let pre = format!("{path}/");
                if let Some(b) = files.remove(path) {
                    files.insert(dest.clone(), b);
                } else {
                    dirs.remove(path);
                    dirs.insert(dest.clone());
                    let moved: Vec<String> = files.keys().filter(|k| k.starts_with(&pre)).cloned().collect();
                    for k in moved {
                        let b = files.remove(&k).unwrap();
                        files.insert(format!("{dest}/{}", &k[pre.len()..]), b);
                    }
                    let moved: Vec<String> = dirs.iter().filter(|k| k.starts_with(&pre)).cloned().collect();
                    for k in moved {
                        dirs.remove(&k);
                        dirs.insert(format!("{dest}/{}", &k[pre.len()..]));
                    }
                }
                (if there { "204 No Content" } else { "201 Created" }, String::new(), Vec::new())
            }
            "PROPFIND" => {
                let files = self.files.lock().unwrap();
                let dirs = self.dirs.lock().unwrap();
                let dir_xml = |d: &str| format!("<d:response><d:href>{}/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>", enc(d));
                let file_xml = |f: &str, b: &[u8]| {
                    format!(
                        "<d:response><d:href>{}</d:href><d:propstat><d:prop><d:getetag>{}</d:getetag><d:getcontentlength>{}</d:getcontentlength><d:resourcetype/></d:prop></d:propstat></d:response>",
                        enc(f),
                        etag(b).replace('"', "&quot;"),
                        b.len()
                    )
                };
                let mut xml = String::from(r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">"#);
                if let Some(b) = files.get(path) {
                    xml.push_str(&file_xml(path, b));
                } else if dirs.contains(path) {
                    xml.push_str(&dir_xml(path));
                    if headers.get("depth").map(String::as_str) != Some("0") {
                        for d in dirs.iter().filter(|d| parent(d) == path) {
                            xml.push_str(&dir_xml(d));
                        }
                        for (f, b) in files.iter().filter(|(f, _)| parent(f) == path) {
                            xml.push_str(&file_xml(f, b));
                        }
                    }
                } else {
                    return ("404 Not Found", String::new(), Vec::new());
                }
                xml.push_str("</d:multistatus>");
                ("207 Multi-Status", "Content-Type: application/xml\r\n".into(), xml.into_bytes())
            }
            _ => ("405 Method Not Allowed", String::new(), Vec::new()),
        }
    }

    /// The server's files under /dav/Bramble (paths inside it), hidden ones left out unless `all`.
    fn listing(&self, all: bool) -> BTreeMap<String, Vec<u8>> {
        self.files
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(k, v)| k.strip_prefix("/dav/Bramble/").map(|r| (r.to_string(), v.clone())))
            .filter(|(k, _)| all || !k.split('/').any(|p| p.starts_with('.')))
            .collect()
    }

    fn put(&self, rel: &str, b: &[u8]) {
        self.files.lock().unwrap().insert(format!("/dav/Bramble/{rel}"), b.to_vec());
    }

    fn remove(&self, rel: &str) {
        self.files.lock().unwrap().remove(&format!("/dav/Bramble/{rel}"));
    }
}

/// One computer: its synced folder and its data folder (manifest, trash, log).
struct Side {
    cfg: Config,
    data: PathBuf,
    device: String,
}

fn scratch(test: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kn-sync").join(test);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

impl Side {
    fn new(dir: &Path, device: &str, url: &str) -> Side {
        let cfg = Config { on: true, url: url.into(), user: "user".into(), password: "secret".into(), remote_folder: "Bramble".into(), local_folder: dir.join(device).join("Bramble") };
        Side { cfg, data: dir.join(device).join("data"), device: device.into() }
    }

    fn sync(&self) -> Result<Report, Error> {
        kn_sync::sync_with(&self.cfg, &self.data, &self.device)
    }

    fn ok(&self) -> Report {
        self.sync().unwrap_or_else(|e| panic!("{} couldn’t sync: {e}", self.device))
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.cfg.local_folder.join(rel)
    }

    /// Written as a finished save (dated 10 s ago, so it isn't taken as being written).
    fn write(&self, rel: &str, b: &[u8]) {
        let p = self.path(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b).unwrap();
        settle(&p);
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.path(rel)).ok()
    }

    /// The folder's files (paths inside it), hidden ones left out.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        tree(&self.cfg.local_folder)
    }

    /// The local trash's files (paths inside trash/<date>/).
    fn trash(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        for day in std::fs::read_dir(self.data.join("trash")).into_iter().flatten().flatten() {
            out.extend(tree(&day.path()));
        }
        out
    }

    fn log(&self) -> String {
        std::fs::read_to_string(kn_sync::log_path(&self.data)).unwrap_or_default()
    }
}

fn settle(p: &Path) {
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
    if p.is_dir() {
        for e in std::fs::read_dir(p).unwrap().flatten() {
            settle(&e.path());
        }
    }
    set_modified(p, t);
}

#[cfg(windows)]
fn set_modified(p: &Path, t: std::time::SystemTime) {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    let flags = if p.is_dir() {
        FILE_FLAG_BACKUP_SEMANTICS
    } else {
        0
    };
    std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(flags)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

#[cfg(not(windows))]
fn set_modified(p: &Path, t: std::time::SystemTime) {
    let file = if p.is_dir() {
        std::fs::File::open(p).unwrap()
    } else {
        std::fs::File::options().write(true).open(p).unwrap()
    };
    file.set_modified(t).unwrap();
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(d: &Path, rel: &str, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if e.path().is_dir() { walk(&e.path(), &r, out) } else { out.insert(r, std::fs::read(e.path()).unwrap()); }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

/// A Keydeck package document (a folder) with an index and a picture.
fn write_package(s: &Side, rel: &str, index: &[u8]) {
    s.write(&format!("{rel}/Index.zip"), index);
    s.write(&format!("{rel}/Data/picture.png"), b"\x89PNG picture");
    s.write(&format!("{rel}/Metadata/Properties.plist"), b"<plist/>");
    settle(&s.path(rel));
}

fn server_trash(srv: &Dav) -> Vec<String> {
    srv.listing(true).into_keys().filter(|k| k.starts_with(".bramble-trash/")).collect()
}

fn two(test: &str) -> (Arc<Dav>, Side, Side) {
    let (srv, url) = Dav::start();
    let dir = scratch(test);
    (srv, Side::new(&dir, "alpha", &url), Side::new(&dir, "beta", &url))
}

#[test]
fn first_sync_both_directions() {
    let (srv, a, b) = two("first");
    a.write("Letters/Report.pages", b"report v1");
    write_package(&a, "Keydeck/Talk.key", b"index v1");
    a.write("loose.txt", b"in the top folder");
    b.write("Values/Budget.numbers", b"budget v1");
    a.write("Letters/~$lock.docx", b"lock");
    a.write("Letters/.hidden", b"hidden");

    let r = a.ok();
    assert_eq!(r.uploaded, 3, "{r:?}");
    let r = b.ok();
    assert_eq!((r.uploaded, r.downloaded, r.conflicts), (1, 3, 0), "{r:?}");
    a.ok();
    let want: Vec<&str> = vec!["Keydeck/Talk.key/Data/picture.png", "Keydeck/Talk.key/Index.zip", "Keydeck/Talk.key/Metadata/Properties.plist", "Letters/Report.pages", "Values/Budget.numbers", "loose.txt"];
    let mut have_a = a.files();
    have_a.remove("Letters/~$lock.docx");
    assert_eq!(have_a.keys().map(String::as_str).collect::<Vec<_>>(), want);
    assert_eq!(have_a, b.files());
    assert_eq!(srv.listing(false), b.files());
    // temp, lock and hidden files stay where they are
    assert!(b.read("Letters/~$lock.docx").is_none() && b.read("Letters/.hidden").is_none());
    for f in APP_DIRS {
        assert!(b.path(f).is_dir());
    }
    // all in step: nothing more to do
    assert_eq!(a.ok().summary(), "Up to date");
    assert_eq!(b.ok().summary(), "Up to date");
    assert!(a.log().contains("upload") && b.log().contains("download"));
}

const APP_DIRS: [&str; 3] = ["Letters", "Values", "Keydeck"];

#[test]
fn edits_on_each_side() {
    let (srv, a, b) = two("edits");
    a.write("Letters/Report.pages", b"report v1");
    write_package(&a, "Keydeck/Talk.key", b"index v1");
    a.ok();
    b.ok();

    a.write("Letters/Report.pages", b"report v2 from alpha");
    write_package(&a, "Keydeck/Talk.key", b"index v2");
    assert_eq!(a.ok().uploaded, 2);
    let r = b.ok();
    assert_eq!((r.downloaded, r.conflicts), (2, 0), "{r:?}");
    assert_eq!(b.read("Letters/Report.pages").unwrap(), b"report v2 from alpha");
    assert_eq!(b.read("Keydeck/Talk.key/Index.zip").unwrap(), b"index v2");
    // (the version it replaced kept in the local trash)
    assert_eq!(b.trash().get("Letters/Report.pages").map(Vec::as_slice), Some(&b"report v1"[..]));

    b.write("Letters/Report.pages", b"report v3 from beta");
    assert_eq!(b.ok().uploaded, 1);
    assert_eq!(a.ok().downloaded, 1);
    assert_eq!(a.read("Letters/Report.pages").unwrap(), b"report v3 from beta");
    assert_eq!(srv.listing(false), a.files());
}

#[test]
fn a_conflict_keeps_both() {
    let (srv, a, b) = two("conflict");
    a.write("Letters/Report.pages", b"v1");
    a.ok();
    b.ok();
    a.write("Letters/Report.pages", b"alpha's edit");
    b.write("Letters/Report.pages", b"beta's edit");
    a.ok();
    let r = b.ok();
    assert_eq!(r.conflicts, 1, "{r:?}");
    // beta keeps its own under the name; alpha's is next to it, named after alpha
    assert_eq!(b.read("Letters/Report.pages").unwrap(), b"beta's edit");
    let copies: Vec<(String, Vec<u8>)> = b.files().into_iter().filter(|(k, _)| k.contains("(conflict from alpha ")).collect();
    assert_eq!(copies.len(), 1, "{:?}", b.files().keys());
    assert_eq!(copies[0].1, b"alpha's edit");
    assert!(copies[0].0.starts_with("Letters/Report (conflict from alpha ") && copies[0].0.ends_with(").pages"));
    // both on the server, and on alpha after its next sync
    assert_eq!(srv.listing(false), b.files());
    a.ok();
    assert_eq!(a.files(), b.files());
    assert!(b.log().contains("conflict"));
    // both new on each side with the same name and different contents: both kept too
    a.write("Values/New.numbers", b"alpha's new");
    b.write("Values/New.numbers", b"beta's new");
    a.ok();
    assert_eq!(b.ok().conflicts, 1);
    a.ok();
    assert_eq!(a.files(), b.files());
    let news: Vec<_> = a.files().into_iter().filter(|(k, _)| k.starts_with("Values/New")).map(|(_, v)| v).collect();
    assert_eq!(news.len(), 2);
    // and the same file new on both sides isn't a conflict
    a.write("Values/Same.numbers", b"same");
    b.write("Values/Same.numbers", b"same");
    a.ok();
    assert_eq!(b.ok().conflicts, 0);
}

#[test]
fn a_local_delete_goes_to_the_server_trash() {
    let (srv, a, b) = two("local-delete");
    a.write("Letters/Old.pages", b"old letter");
    write_package(&a, "Keydeck/Old.key", b"old deck");
    a.ok();
    b.ok();
    std::fs::remove_file(a.path("Letters/Old.pages")).unwrap();
    std::fs::remove_dir_all(a.path("Keydeck/Old.key")).unwrap();
    let r = a.ok();
    assert_eq!(r.trashed_server, 2, "{r:?}");
    assert!(srv.listing(false).is_empty());
    let trash = server_trash(&srv);
    assert!(trash.iter().any(|k| k.ends_with("/Letters/Old.pages")), "{trash:?}");
    assert!(trash.iter().any(|k| k.ends_with("/Keydeck/Old.key/Index.zip")), "{trash:?}");
    assert_eq!(srv.listing(true).iter().find(|(k, _)| k.ends_with("/Letters/Old.pages")).unwrap().1, b"old letter");
    // the other computer: gone from the folder, kept in its trash
    let r = b.ok();
    assert_eq!(r.trashed_here, 2, "{r:?}");
    assert!(b.read("Letters/Old.pages").is_none());
    assert_eq!(b.trash().get("Letters/Old.pages").unwrap(), b"old letter");
    assert_eq!(b.trash().get("Keydeck/Old.key/Index.zip").unwrap(), b"old deck");
    assert!(a.log().contains("trash-server") && b.log().contains("trash-here"));
}

#[test]
fn a_remote_delete_goes_to_the_local_trash() {
    let (srv, a, _b) = two("remote-delete");
    a.write("Values/Sheet.numbers", b"numbers");
    a.write("Values/Edited.numbers", b"edited before");
    a.ok();
    srv.remove("Values/Sheet.numbers");
    srv.remove("Values/Edited.numbers");
    // edited here meanwhile: the edit wins, it goes back up
    a.write("Values/Edited.numbers", b"edited after");
    let r = a.ok();
    assert_eq!((r.trashed_here, r.uploaded), (1, 1), "{r:?}");
    assert!(a.read("Values/Sheet.numbers").is_none());
    assert_eq!(a.trash().get("Values/Sheet.numbers").unwrap(), b"numbers");
    assert_eq!(srv.listing(false).get("Values/Edited.numbers").unwrap(), b"edited after");
}

#[test]
fn a_missing_manifest_never_deletes() {
    let (srv, a, _b) = two("no-manifest");
    a.write("Letters/One.pages", b"one");
    a.write("Letters/Two.pages", b"two");
    a.ok();
    // the manifest lost, and a file gone here
    for e in std::fs::read_dir(&a.data).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with("manifest-") {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    std::fs::remove_file(a.path("Letters/One.pages")).unwrap();
    let r = a.ok();
    assert_eq!((r.trashed_server, r.trashed_here, r.conflicts, r.downloaded), (0, 0, 0, 1), "{r:?}");
    assert_eq!(a.read("Letters/One.pages").unwrap(), b"one");
    assert_eq!(srv.listing(false).len(), 2);
    assert!(server_trash(&srv).is_empty());
    // the server's folder gone instead: the folder here is sent up again, nothing deleted
    for e in std::fs::read_dir(&a.data).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with("manifest-") {
            std::fs::remove_file(e.path()).unwrap();
        }
    }
    srv.remove("Letters/One.pages");
    settle(&a.path("Letters/One.pages"));
    let r = a.ok();
    assert_eq!((r.uploaded, r.trashed_here), (1, 0), "{r:?}");
    assert_eq!(a.files().len(), 2);
}

#[test]
fn an_emptied_folder_stops_the_sync() {
    let (srv, a, b) = two("empty-guard");
    for n in 0..6 {
        a.write(&format!("Letters/Doc {n}.pages"), format!("doc {n}").as_bytes());
    }
    a.ok();
    b.ok();
    // everything gone here (a drive not mounted, a mistake): stop, delete nothing
    std::fs::remove_dir_all(&a.cfg.local_folder).unwrap();
    let e = a.sync().unwrap_err();
    assert!(matches!(e, Error::Stopped(_)), "{e}");
    std::fs::create_dir_all(&a.cfg.local_folder).unwrap();
    let e = a.sync().unwrap_err();
    assert!(matches!(e, Error::Stopped(_)), "{e}");
    assert!(e.to_string().contains("nothing was synced or deleted"), "{e}");
    assert_eq!(srv.listing(false).len(), 6);
    assert!(server_trash(&srv).is_empty());
    let st = kn_sync::Status::load(&a.data);
    assert!(st.failed && st.summary.contains("None of the 6"), "{st:?}");
    // the same when the server's folder is emptied: beta keeps its files
    for n in 0..6 {
        srv.remove(&format!("Letters/Doc {n}.pages"));
    }
    assert!(matches!(b.sync(), Err(Error::Stopped(_))));
    assert_eq!(b.files().len(), 6);
    assert!(b.trash().is_empty());
}

#[test]
fn a_rename_moves_the_old_name_to_the_trash() {
    let (srv, a, b) = two("rename");
    a.write("Letters/Draft.pages", b"the letter");
    a.ok();
    b.ok();
    std::fs::rename(a.path("Letters/Draft.pages"), a.path("Letters/Final.pages")).unwrap();
    let r = a.ok();
    assert_eq!((r.uploaded, r.trashed_server), (1, 1), "{r:?}");
    assert_eq!(srv.listing(false).keys().collect::<Vec<_>>(), vec!["Letters/Final.pages"]);
    let r = b.ok();
    assert_eq!((r.downloaded, r.trashed_here), (1, 1), "{r:?}");
    assert_eq!(b.read("Letters/Final.pages").unwrap(), b"the letter");
    assert!(b.read("Letters/Draft.pages").is_none());
    assert_eq!(b.trash().get("Letters/Draft.pages").unwrap(), b"the letter");
}

#[test]
fn an_interrupted_upload_leaves_nothing_half_written() {
    let (srv, a, b) = two("interrupted");
    a.write("Letters/A.pages", b"aaaa");
    a.write("Letters/B.pages", b"bbbb");
    write_package(&a, "Keydeck/C.key", b"cccc");
    *srv.fail_after.lock().unwrap() = Some(2);
    assert!(a.sync().is_err());
    // what's on the server under its own name is whole; the rest isn't there at all
    for (k, v) in srv.listing(false) {
        assert_eq!(a.read(&k).unwrap(), v, "{k}");
    }
    assert!(srv.listing(false).len() < 5);
    assert!(kn_sync::Status::load(&a.data).failed);
    // a half-sent temp file another sync left behind is never taken for a document
    srv.put("Letters/.A.pages.bramble-up-999", b"aa");
    *srv.fail_after.lock().unwrap() = None;
    let r = a.ok();
    assert!(r.uploaded >= 1, "{r:?}");
    assert_eq!(srv.listing(false), a.files());
    b.ok();
    assert_eq!(b.files(), a.files());
    // a download cut short leaves its temp file hidden; the next one starts again
    std::fs::write(b.path("Letters/.A.pages.bramble-part"), b"a").unwrap();
    a.write("Letters/A.pages", b"aaaa 2");
    a.ok();
    b.ok();
    assert_eq!(b.read("Letters/A.pages").unwrap(), b"aaaa 2");
    assert!(!b.path("Letters/.A.pages.bramble-part").exists());
}

#[test]
fn two_apps_never_sync_at_once() {
    let (srv, a, _b) = two("lock");
    a.write("Letters/A.pages", b"a");
    let held = kn_sync::try_lock(&a.data).expect("lock");
    assert!(kn_sync::try_lock(&a.data).is_none());
    assert!(matches!(a.sync(), Err(Error::Busy)));
    assert!(srv.listing(false).is_empty());
    drop(held);
    assert_eq!(a.ok().uploaded, 1);
    // from another thread (another app's worker) too
    let held = kn_sync::try_lock(&a.data).unwrap();
    let cfg = a.cfg.clone();
    let data = a.data.clone();
    let r = std::thread::spawn(move || kn_sync::sync_with(&cfg, &data, "alpha")).join().unwrap();
    assert!(matches!(r, Err(Error::Busy)));
    drop(held);
}

#[test]
fn a_file_being_written_waits() {
    let (srv, a, _b) = two("busy");
    std::fs::create_dir_all(a.path("Letters")).unwrap();
    std::fs::write(a.path("Letters/Saving.pages"), b"half").unwrap();
    let r = a.ok();
    assert_eq!((r.uploaded, r.waiting), (0, 1), "{r:?}");
    assert!(srv.listing(false).is_empty());
    settle(&a.path("Letters/Saving.pages"));
    assert_eq!(a.ok().uploaded, 1);
}

#[test]
fn changing_the_local_folder() {
    let (srv, mut a, b) = two("move-folder");
    a.write("Letters/A.pages", b"a");
    write_package(&a, "Keydeck/T.key", b"t");
    a.ok();
    b.ok();
    let old = a.cfg.local_folder.clone();
    let new = old.parent().unwrap().join("Elsewhere").join("Synced");
    // a name the new folder already has stays where it was
    std::fs::create_dir_all(new.join("Letters")).unwrap();
    std::fs::write(new.join("Letters/Mine.pages"), b"already there").unwrap();
    a.write("Letters/Mine.pages", b"in the old folder");
    let m = kn_sync::move_folder(&old, &new).unwrap();
    assert_eq!(m.left, vec!["Letters/Mine.pages".to_string()]);
    assert_eq!(std::fs::read(old.join("Letters/Mine.pages")).unwrap(), b"in the old folder");
    assert_eq!(std::fs::read(new.join("Letters/A.pages")).unwrap(), b"a");
    assert!(kn_sync::move_folder(&new, &new.join("inside")).is_err());
    for e in std::fs::read_dir(new.join("Letters")).unwrap().flatten() {
        settle(&e.path());
    }
    a.cfg.local_folder = new.clone();
    let r = a.ok();
    // nothing deleted anywhere, nothing taken as a conflict; the new file sent
    assert_eq!((r.trashed_server, r.trashed_here, r.conflicts, r.uploaded), (0, 0, 0, 1), "{r:?}");
    assert!(server_trash(&srv).is_empty());
    assert_eq!(srv.listing(false).get("Letters/Mine.pages").unwrap(), b"already there");
    assert_eq!(srv.listing(false).len(), 5);
    b.ok();
    assert_eq!(b.files(), tree(&new));
}

#[test]
fn a_wrong_password_is_said() {
    let (_srv, mut a, _b) = two("password");
    a.cfg.password = "wrong".into();
    let e = a.sync().unwrap_err();
    assert!(e.to_string().contains("refused the user name or password"), "{e}");
    assert!(kn_sync::test_connection(&a.cfg).is_some());
    a.cfg.password = "secret".into();
    assert_eq!(kn_sync::test_connection(&a.cfg), None);
}

/// The same rules against a real WebDAV server (`rclone serve webdav`), when rclone is installed:
/// packages moved into place whole, trash moves, conflicts.
#[test]
fn against_rclone() {
    let Ok(_) = std::process::Command::new("rclone").arg("version").output() else { return eprintln!("skipped: rclone not installed") };
    let dir = scratch("rclone");
    let served = dir.join("server");
    std::fs::create_dir_all(&served).unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = std::process::Command::new("rclone")
        .args(["serve", "webdav", "--addr", &format!("127.0.0.1:{port}"), "--user", "user", "--pass", "secret"])
        .arg(&served)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let result = std::panic::catch_unwind(|| {
        let url = format!("http://127.0.0.1:{port}");
        let (a, b) = (Side::new(&dir, "alpha", &url), Side::new(&dir, "beta", &url));
        a.write("Letters/Report.pages", b"report v1");
        write_package(&a, "Keydeck/Talk.key", b"index v1");
        b.write("Values/Budget.numbers", b"budget");
        assert_eq!(a.ok().uploaded, 2);
        assert_eq!(b.ok().downloaded, 2);
        a.ok();
        assert_eq!(a.files(), b.files());
        assert_eq!(tree(&served.join("Bramble")), a.files());
        // a package edited: replaced whole on the server
        std::fs::remove_file(a.path("Keydeck/Talk.key/Data/picture.png")).unwrap();
        write_package(&a, "Keydeck/Talk.key", b"index v2");
        std::fs::remove_file(a.path("Keydeck/Talk.key/Metadata/Properties.plist")).unwrap();
        settle(&a.path("Keydeck/Talk.key"));
        a.ok();
        b.ok();
        assert_eq!(b.files(), a.files());
        assert!(b.read("Keydeck/Talk.key/Metadata/Properties.plist").is_none());
        // both edit: both kept; a delete: to the server's trash, then the other's local trash
        a.write("Letters/Report.pages", b"alpha's");
        b.write("Letters/Report.pages", b"beta's");
        a.ok();
        assert_eq!(b.ok().conflicts, 1);
        a.ok();
        assert_eq!(a.files(), b.files());
        std::fs::remove_file(a.path("Values/Budget.numbers")).unwrap();
        assert_eq!(a.ok().trashed_server, 1);
        assert_eq!(b.ok().trashed_here, 1);
        assert_eq!(b.trash().get("Values/Budget.numbers").unwrap(), b"budget");
        assert!(served.join("Bramble/.bramble-trash").is_dir());
        assert_eq!(a.ok().summary(), "Up to date");
        assert_eq!(b.ok().summary(), "Up to date");
    });
    let _ = child.kill();
    let _ = child.wait();
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// A phone's app (sync_app): only its own app's folder, nothing else of the server's.
fn phone_sync(p: &Side, app: &str, hold: &[&str]) -> Report {
    let hold: Vec<PathBuf> = hold.iter().map(|r| p.path(r)).collect();
    kn_sync::sync_app(&p.cfg, app, &p.data, &p.device, &hold).unwrap_or_else(|e| panic!("{} couldn’t sync: {e}", p.device))
}

#[test]
fn a_phone_app_syncs_only_its_own_folder() {
    let (srv, a, phone) = two("phone-scope");
    a.write("Letters/Report.docx", b"report");
    a.write("Values/Budget.xlsx", b"budget");
    a.write("loose.txt", b"top");
    a.ok();
    let r = phone_sync(&phone, "Letters", &[]);
    assert_eq!((r.downloaded, r.uploaded), (1, 0), "{r:?}");
    assert_eq!(phone.files().keys().map(String::as_str).collect::<Vec<_>>(), vec!["Letters/Report.docx"]);
    // a new letter on the phone reaches the computer, at the same place
    phone.write("Letters/From phone.pages", b"typed on the phone");
    assert_eq!(phone_sync(&phone, "Letters", &[]).uploaded, 1);
    a.ok();
    assert_eq!(a.read("Letters/From phone.pages").unwrap(), b"typed on the phone");
    // deleted on the phone: into the server's one trash, as a computer's delete
    std::fs::remove_file(phone.path("Letters/Report.docx")).unwrap();
    assert_eq!(phone_sync(&phone, "Letters", &[]).trashed_server, 1);
    assert!(server_trash(&srv).iter().any(|k| k.ends_with("/Letters/Report.docx")), "{:?}", server_trash(&srv));
    // the other apps' files on the server are left alone
    assert_eq!(srv.listing(false).get("Values/Budget.xlsx").unwrap(), b"budget");
    assert_eq!(phone_sync(&phone, "Letters", &[]).summary(), "Up to date");
}

#[test]
fn an_open_document_is_never_replaced() {
    let (srv, a, phone) = two("phone-hold");
    a.write("Letters/Open.docx", b"v1");
    a.write("Letters/Gone.docx", b"going");
    a.ok();
    phone_sync(&phone, "Letters", &[]);
    // a newer version arrives while it's open on the phone: both kept
    a.write("Letters/Open.docx", b"v2 from the computer");
    a.ok();
    let r = phone_sync(&phone, "Letters", &["Letters/Open.docx", "Letters/Gone.docx"]);
    assert_eq!(r.conflicts, 1, "{r:?}");
    assert_eq!(phone.read("Letters/Open.docx").unwrap(), b"v1");
    let copies: Vec<_> = phone.files().into_iter().filter(|(k, _)| k.starts_with("Letters/Open (conflict from alpha ")).collect();
    assert_eq!(copies.len(), 1, "{:?}", phone.files().keys());
    assert_eq!(copies[0].1, b"v2 from the computer");
    // deleted on the server while open: sent again rather than trashed under it
    srv.remove("Letters/Gone.docx");
    let r = phone_sync(&phone, "Letters", &["Letters/Gone.docx"]);
    assert_eq!((r.trashed_here, r.uploaded), (0, 1), "{r:?}");
    assert_eq!(phone.read("Letters/Gone.docx").unwrap(), b"going");
    // closed again: the computer's next edit comes in as usual
    a.ok();
    a.write("Letters/Open.docx", b"v3");
    a.ok();
    assert_eq!(phone_sync(&phone, "Letters", &[]).downloaded, 1);
    assert_eq!(phone.read("Letters/Open.docx").unwrap(), b"v3");
}

#[test]
fn the_app_bridge_keeps_its_own_account() {
    let dir = scratch("bridge");
    // SAFETY: the only test reading the variable, set before kn-sync reads it
    unsafe { std::env::set_var("BRAMBLE_SYNC_HOME", dir.join("cfg")) };
    let root = dir.join("phone").join("Bramble");
    let set = serde_json::json!({"root": root, "on": true, "url": " https://dav.example/dav ", "user": "me", "password": "pw", "folder": ""});
    assert_eq!(kn_sync::app_call("Values", "set", &set)["ready"], true);
    let got = kn_sync::app_call("Values", "get", &serde_json::json!({"root": root}));
    assert_eq!((got["url"].as_str(), got["folder"].as_str(), got["on"].as_bool()), (Some("https://dav.example/dav"), Some("Bramble"), Some(true)));
    assert_eq!(got["local"].as_str().unwrap(), root.join("Values").to_string_lossy());
    assert!(got["presets"].as_array().is_some_and(|p| !p.is_empty()));
    let off = kn_sync::app_call("Values", "set", &serde_json::json!({"root": root, "on": false, "url": "https://dav.example/dav", "user": "me", "password": "pw", "folder": "B"}));
    assert_eq!(off["ready"], true);
    assert_eq!(kn_sync::app_call("Values", "now", &serde_json::json!({"root": root}))["off"], true);
}
