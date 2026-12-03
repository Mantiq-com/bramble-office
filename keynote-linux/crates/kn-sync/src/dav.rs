//! A WebDAV folder: list, read, write, move and delete. Notes' client (nt-core/src/sync.rs: the
//! retries and back-off, redirects that keep the password only on the same server, the system's
//! certificates, files streamed both ways), with MOVE and DELETE added for the folder sync.

use std::path::Path;
use std::time::Duration;

use crate::{Error, Result};

pub(crate) struct Response {
    pub status: u16,
    pub etag: Option<String>,
    pub body: Vec<u8>,
    /// how long the service asked us to wait (429, 503)
    retry_after: Option<Duration>,
}

/// Why a request failed: worth trying again (a dropped connection, a timeout), or not.
enum Failure {
    Busy(Error),
    Final(Error),
}
use Failure::{Busy, Final};

fn failure(e: ureq::Error) -> Failure {
    let text = e.to_string();
    let again = match &e {
        ureq::Error::Timeout(_) => true,
        ureq::Error::Io(io) => matches!(
            io.kind(),
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
        ),
        _ => false,
    };
    let e = Error::Network(if text.contains("invalid peer certificate") {
        format!("The server’s certificate isn’t trusted on this device ({}). Add its certificate authority to the system’s certificates, or use an address with a trusted certificate.", text.rsplit(": ").next().unwrap_or(&text))
    } else {
        format!("Couldn’t reach the service ({text}).")
    });
    if again { Busy(e) } else { Final(e) }
}

/// How long before try `n + 1`: 0.5 s doubling, up to 30 s, give or take half.
fn backoff(n: u32) -> Duration {
    let base = (0.5 * f64::from(1u32 << n.min(6))).min(30.0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let jitter = 0.5 + f64::from(nanos % 1000) / 1000.0;
    Duration::from_secs_f64(base * jitter)
}

/// Tries of one request before giving up (waiting longer each time).
const TRIES: u32 = 5;

/// What a request sends: bytes, or a file read as it goes.
#[derive(Clone, Copy)]
enum Payload<'a> {
    Bytes(&'a [u8]),
    File(&'a Path),
}

/// An entry of a folder listing.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub name: String,
    pub dir: bool,
    /// the ETag, or "modified|length" when the server gives none
    pub etag: String,
    pub size: u64,
}

/// Where a redirect from `from` to `location` goes, when the password may follow it: the same host
/// and port, and not from https to http.
fn redirect_target(from: &str, location: &str) -> Option<String> {
    let split = |u: &str| -> Option<(String, String)> {
        let (scheme, rest) = u.split_once("://")?;
        let host = rest.split('/').next().unwrap_or(rest);
        let port = if host.contains(':') { String::new() } else if scheme.eq_ignore_ascii_case("https") { ":443".into() } else { ":80".into() };
        Some((scheme.to_ascii_lowercase(), format!("{}{port}", host.to_ascii_lowercase())))
    };
    let (scheme, host) = split(from)?;
    if location.starts_with('/') && !location.starts_with("//") {
        let authority = from.split_once("://")?.1.split('/').next()?;
        return Some(format!("{scheme}://{authority}{location}"));
    }
    let (to_scheme, to_host) = split(location)?;
    let same_host = to_host == host || (scheme == "http" && to_scheme == "https" && to_host.trim_end_matches(":443") == host.trim_end_matches(":80"));
    (same_host && !(scheme == "https" && to_scheme == "http")).then(|| location.to_string())
}

/// Whether TLS checks certificates against the system's store (and the user's own CAs, so a NAS
/// with its own certificate works). Android needs the platform verifier set up over JNI first.
static SYSTEM_CERTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(!cfg!(target_os = "android"));

/// Check servers' certificates against the system's store from now on (Android: once the
/// platform verifier is initialised).
pub fn use_system_certificates(on: bool) {
    SYSTEM_CERTS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn base64(data: &[u8]) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

pub(crate) struct Dav {
    base: String,
    auth: String,
    agent: ureq::Agent,
}

impl Dav {
    pub(crate) fn new(url: &str, user: &str, password: &str) -> Dav {
        let idle = Duration::from_secs(120);
        let certs = if SYSTEM_CERTS.load(std::sync::atomic::Ordering::Relaxed) { ureq::tls::RootCerts::PlatformVerifier } else { ureq::tls::RootCerts::WebPki };
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .timeout_resolve(Some(Duration::from_secs(15)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(idle))
            .timeout_per_write(Some(idle))
            .max_redirects(0)
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(certs).build())
            .build()
            .into();
        Dav { base: url.trim().trim_end_matches('/').to_string(), auth: format!("Basic {}", base64(format!("{}:{}", user.trim(), password).as_bytes())), agent }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        let mut u = self.base.clone();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            u.push('/');
            for b in part.bytes() {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    u.push(b as char);
                } else {
                    u.push_str(&format!("%{b:02X}"));
                }
            }
        }
        if path.ends_with('/') {
            u.push('/');
        }
        u
    }

    fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<Response> {
        self.request(method, path, headers, Payload::Bytes(body), None)
    }

    /// One request, tried again (waiting longer each time) when the service is busy or the
    /// connection drops. With `sink`, the answer's body is written there as it comes.
    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Payload, sink: Option<&Path>) -> Result<Response> {
        let mut try_no = 0;
        loop {
            try_no += 1;
            let (r, wait) = match self.request_once(method, path, headers, body, sink) {
                Ok(r) if matches!(r.status, 429 | 502 | 503 | 504) => {
                    let wait = r.retry_after;
                    (Ok(r), wait)
                }
                Err(Busy(e)) => (Err(e), None),
                Ok(r) => return Ok(r),
                Err(Final(e)) => return Err(e),
            };
            if try_no >= TRIES {
                return match r {
                    Ok(r) => Err(Error::Network(format!("The service is busy ({}); sync will try again later.", r.status))),
                    Err(e) => Err(e),
                };
            }
            std::thread::sleep(wait.unwrap_or_else(|| backoff(try_no)));
        }
    }

    fn request_once(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Payload, sink: Option<&Path>) -> std::result::Result<Response, Failure> {
        let mut url = self.url(path);
        let mut method = method;
        let mut hops = 0;
        let bad = |e: String| Final(Error::Network(e));
        let mut r = loop {
            let mut req = ureq::http::Request::builder()
                .method(ureq::http::Method::from_bytes(method.as_bytes()).map_err(|e| bad(e.to_string()))?)
                .uri(&url)
                .header("Authorization", &self.auth);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            let sent = match body {
                Payload::Bytes(b) => self.agent.run(req.body(b).map_err(|e| bad(e.to_string()))?),
                Payload::File(p) => {
                    let f = std::fs::File::open(p).map_err(|e| Final(e.into()))?;
                    self.agent.run(req.body(f).map_err(|e| bad(e.to_string()))?)
                }
            };
            let r = sent.map_err(failure)?;
            let to = r.headers().get("location").and_then(|v| v.to_str().ok()).and_then(|l| redirect_target(&url, l));
            match (r.status().as_u16(), to) {
                (301 | 302 | 303 | 307 | 308, Some(to)) if hops < 5 => {
                    if r.status().as_u16() == 303 {
                        method = "GET";
                    }
                    url = to;
                    hops += 1;
                }
                (301 | 302 | 303 | 307 | 308, None) => {
                    return Err(Final(Error::Network("The service sent sync to another server (use its address in Settings).".into())));
                }
                _ => break r,
            }
        };
        let status = r.status().as_u16();
        if status == 401 || status == 403 {
            return Err(Final(Error::Network("The service refused the user name or password (use an app password where the service has them).".into())));
        }
        let etag = r.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
        let retry_after = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).map(|s| Duration::from_secs(s.min(60)));
        let lost = |e: std::io::Error| Busy(Error::Network(format!("Couldn’t reach the service ({e}).")));
        let body = match sink {
            Some(p) if (200..300).contains(&status) => {
                // streamed into the caller's temp file (it renames it once whole)
                let mut out = std::fs::File::create(p).map_err(|e| Final(e.into()))?;
                let mut reader = r.body_mut().as_reader();
                std::io::copy(&mut reader, &mut out).map_err(lost)?;
                out.sync_all().map_err(|e| Final(e.into()))?;
                Vec::new()
            }
            _ => r.body_mut().with_config().limit(1 << 31).read_to_vec().map_err(|e| Busy(Error::Network(format!("Couldn’t reach the service ({e}).")))).unwrap_or_default(),
        };
        Ok(Response { status, etag, body, retry_after })
    }

    /// The files and folders in `path` (None: it doesn't exist).
    pub(crate) fn list(&self, path: &str) -> Result<Option<Vec<Entry>>> {
        let r = self.propfind(&format!("{path}/"), "1")?;
        let Some(xml) = r else { return Ok(None) };
        let folder = url_path(&self.url(&format!("{path}/")));
        Ok(Some(parse_propfind(&xml).into_iter().filter(|(p, _)| clean(p) != clean(&folder)).map(|(_, e)| e).collect()))
    }

    /// `path` itself (None: it doesn't exist).
    pub(crate) fn stat(&self, path: &str) -> Result<Option<Entry>> {
        let Some(xml) = self.propfind(path, "0")? else { return Ok(None) };
        let want = clean(&url_path(&self.url(path)));
        let all = parse_propfind(&xml);
        Ok(all.iter().find(|(p, _)| clean(p) == want).or(all.first()).map(|(_, e)| e.clone()))
    }

    fn propfind(&self, path: &str, depth: &str) -> Result<Option<String>> {
        let q = br#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:getetag/><d:getlastmodified/><d:getcontentlength/><d:resourcetype/></d:prop></d:propfind>"#;
        let r = self.send("PROPFIND", path, &[("Depth", depth), ("Content-Type", "application/xml")], q)?;
        if r.status == 404 {
            return Ok(None);
        }
        if r.status != 207 && !(200..300).contains(&r.status) {
            return Err(Error::Network(format!("Listing {path} failed ({}).", r.status)));
        }
        Ok(Some(String::from_utf8_lossy(&r.body).into_owned()))
    }

    pub(crate) fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let r = self.send("GET", path, &[], &[])?;
        match r.status {
            404 => Ok(None),
            200..=299 => Ok(Some(r.body)),
            s => Err(Error::Network(format!("Reading {path} failed ({s})."))),
        }
    }

    /// Read `path` into the file `to`, as it comes (false: it isn't there).
    pub(crate) fn get_to(&self, path: &str, to: &Path) -> Result<bool> {
        let r = self.request("GET", path, &[], Payload::Bytes(&[]), Some(to))?;
        match r.status {
            404 => Ok(false),
            200..=299 => Ok(true),
            s => Err(Error::Network(format!("Reading {path} failed ({s})."))),
        }
    }

    pub(crate) fn put(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let r = self.send("PUT", path, &[("Content-Type", "application/octet-stream")], bytes)?;
        if !(200..300).contains(&r.status) {
            return Err(Error::Network(format!("Saving {path} failed ({}).", r.status)));
        }
        Ok(())
    }

    /// Write `path` from a local file, read as it's sent.
    pub(crate) fn put_file(&self, path: &str, from: &Path) -> Result<()> {
        let r = self.request("PUT", path, &[("Content-Type", "application/octet-stream")], Payload::File(from), None)?;
        if !(200..300).contains(&r.status) {
            return Err(Error::Network(format!("Saving {path} failed ({}).", r.status)));
        }
        let _ = r.etag;
        Ok(())
    }

    /// Make folder `path` (one level; its parent must be there). Fine when it's already there.
    pub(crate) fn mkcol(&self, path: &str) -> Result<()> {
        let r = self.send("MKCOL", path, &[], &[])?;
        // 201 made; 405 already there; some servers answer 301
        if !(200..300).contains(&r.status) && ![405, 301].contains(&r.status) {
            return Err(Error::Network(format!("Making the folder {path} failed ({}).", r.status)));
        }
        Ok(())
    }

    /// Make folder `path` and its parents when missing.
    pub(crate) fn make_folders(&self, path: &str) -> Result<()> {
        let mut done = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !done.is_empty() {
                done.push('/');
            }
            done.push_str(part);
            self.mkcol(&done)?;
        }
        Ok(())
    }

    /// MOVE `from` to `to`: the answer's status (201/204 moved; 412 `to` is there and `overwrite`
    /// is off; 404 `from` isn't there).
    pub(crate) fn mv(&self, from: &str, to: &str, overwrite: bool) -> Result<u16> {
        let dest = self.url(to);
        let r = self.send("MOVE", from, &[("Destination", dest.as_str()), ("Overwrite", if overwrite { "T" } else { "F" })], &[])?;
        Ok(r.status)
    }

    /// DELETE `path` (only ever our own temp files and trash older than 30 days).
    pub(crate) fn delete(&self, path: &str) -> Result<()> {
        let r = self.send("DELETE", path, &[], &[])?;
        if !(200..300).contains(&r.status) && r.status != 404 {
            return Err(Error::Network(format!("Removing {path} failed ({}).", r.status)));
        }
        Ok(())
    }
}

fn clean(p: &str) -> String {
    percent_decode(p).trim_end_matches('/').to_string()
}

fn url_path(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.find('/').map(|i| rest[i..].to_string()).unwrap_or_else(|| "/".into())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The text of the first `<x:tag>…</x:tag>` (any namespace prefix) in `block`.
fn tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let lower = block.to_ascii_lowercase();
    let open = find_tag(&lower, 0, tag, false)?;
    let end = lower[open..].find('>')? + open;
    if lower[..end].ends_with('/') {
        return Some("");
    }
    let close = find_tag(&lower, end, tag, true)?;
    Some(&block[end + 1..close])
}

/// The entries of a PROPFIND answer: (href path, entry).
fn parse_propfind(xml: &str) -> Vec<(String, Entry)> {
    let lower = xml.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    loop {
        let Some(open) = find_tag(&lower, from, "response", false) else { break };
        let Some(close) = find_tag(&lower, open, "response", true) else { break };
        let block = &xml[open..close];
        from = close + 1;
        let Some(href) = tag_text(block, "href").map(|h| xml_unescape(h.trim())) else { continue };
        let path = if href.contains("://") { url_path(&href) } else { href };
        let name = clean(&path).rsplit('/').next().unwrap_or("").to_string();
        let dir = find_tag(&block.to_ascii_lowercase(), 0, "collection", false).is_some();
        let etag = tag_text(block, "getetag")
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| format!("{}|{}", tag_text(block, "getlastmodified").unwrap_or(""), tag_text(block, "getcontentlength").unwrap_or("")));
        let size = tag_text(block, "getcontentlength").and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        out.push((path, Entry { name, dir, etag: xml_unescape(&etag), size }));
    }
    out
}

/// Where `<x:tag` (or `</x:tag`) starts in `lower` at or after `from`.
fn find_tag(lower: &str, from: usize, tag: &str, closing: bool) -> Option<usize> {
    let mut i = from;
    while let Some(p) = lower[i..].find('<').map(|p| p + i) {
        let rest = &lower[p + 1..];
        let rest = if closing { rest.strip_prefix('/') } else { Some(rest).filter(|r| !r.starts_with('/')) };
        if let Some(r) = rest {
            let name: String = r.chars().take_while(|c| !c.is_whitespace() && *c != '>' && *c != '/').collect();
            if name.rsplit(':').next() == Some(tag) {
                return Some(p);
            }
        }
        i = p + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_follows_only_to_the_same_server() {
        assert_eq!(redirect_target("https://a.example/dav/x", "/dav2/x").as_deref(), Some("https://a.example/dav2/x"));
        assert_eq!(redirect_target("http://a.example/dav", "https://a.example/dav").as_deref(), Some("https://a.example/dav"));
        assert!(redirect_target("https://a.example/dav", "http://a.example/dav").is_none());
        assert!(redirect_target("https://a.example/dav", "https://b.example/dav").is_none());
    }

    #[test]
    fn listings_are_read() {
        let xml = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/B/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response><d:response><d:href>/dav/B/a%20b.pages</d:href><d:propstat><d:prop><d:getetag>&quot;x1&quot;</d:getetag><d:getcontentlength>12</d:getcontentlength><d:resourcetype/></d:prop></d:propstat></d:response></d:multistatus>"#;
        let e = parse_propfind(xml);
        assert_eq!(e.len(), 2);
        assert_eq!(e[1].1.name, "a b.pages");
        assert_eq!(e[1].1.etag, "\"x1\"");
        assert_eq!(e[1].1.size, 12);
        assert!(e[0].1.dir);
        assert_eq!(base64(b"user:secret"), "dXNlcjpzZWNyZXQ=");
    }
}
