//! One app's synced folder as JSON calls, for the Android apps' Rust bridges (each app's ffi
//! `*_sync`). An Android app can't read another app's files, so each keeps its own account (the
//! config folder its bridge set up: `sync.json`, readable by the app only, as Notes keeps its
//! account there) and syncs only its own folder: `<root>/<App>` on the phone (`root` is
//! `<the app's documents>/Bramble`) with `<server folder>/<App>`, the same paths as the
//! computers' `Documents/Bramble/<App>`. Nothing here holds a document, so any thread can call
//! it (a sync on a worker).

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::{data_dir, device_name, sync_app, test_connection, Config, Error, Status, DEFAULT_REMOTE, PRESETS};

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a.get(k).and_then(Value::as_str).unwrap_or_default()
}

/// The account, with the synced folder here being `root` (the app's own; its place can change
/// with an update or a restore, so the front end names it each time).
fn config(a: &Value) -> Config {
    let mut c = Config::load();
    if !s(a, "root").is_empty() {
        c.local_folder = PathBuf::from(s(a, "root"));
    }
    c
}

/// `method` with `a`:
/// * `get` {root}: {on, url, user, password, folder, ready, presets: [[name, url]…], local (the
///   app's folder), last (seconds since 1970, or null), summary, failed}
/// * `set` {root, on, url, user, password, folder}: the account saved: {ready} or {error}
/// * `test` {root}: Test Connection: {problem: null when it works}
/// * `now` {root, device, hold: [paths of documents open in the app]}: one sync of the app's
///   folder (slow): {ok: true, summary, changed (files here came, went or were added beside
///   others), conflicts} or {ok: false, error, busy (another sync is running), off (sync is off)}
pub fn app_call(app: &str, method: &str, a: &Value) -> Value {
    let cfg = config(a);
    match method {
        "get" => {
            let st = Status::load(&data_dir());
            json!({
                "on": cfg.on, "url": cfg.url, "user": cfg.user, "password": cfg.password, "folder": cfg.remote_folder,
                "ready": cfg.ready(),
                "presets": PRESETS.iter().map(|(n, u)| json!([n, u])).collect::<Vec<_>>(),
                "local": cfg.local_folder.join(app).to_string_lossy(),
                "last": st.last_sync, "summary": st.summary, "failed": st.failed,
            })
        }
        "set" => {
            let folder = s(a, "folder").trim();
            let n = Config {
                on: a.get("on").and_then(Value::as_bool).unwrap_or(false),
                url: s(a, "url").trim().to_string(),
                user: s(a, "user").trim().to_string(),
                password: s(a, "password").to_string(),
                remote_folder: if folder.is_empty() { DEFAULT_REMOTE.into() } else { folder.to_string() },
                local_folder: cfg.local_folder,
            };
            match n.save() {
                Ok(()) => json!({ "ready": n.ready() }),
                Err(e) => json!({ "error": format!("The sync settings couldn’t be saved: {e}") }),
            }
        }
        "test" => json!({ "problem": test_connection(&cfg) }),
        "now" => {
            if !cfg.on || !cfg.ready() {
                return json!({ "ok": false, "off": true, "error": "Sync is off." });
            }
            let device = Some(s(a, "device").trim()).filter(|d| !d.is_empty()).map(str::to_string).unwrap_or_else(device_name);
            let hold: Vec<PathBuf> = a.get("hold").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect();
            match sync_app(&cfg, app, &data_dir(), &device, &hold) {
                Ok(r) => json!({ "ok": true, "summary": r.summary(), "changed": r.changed_here(), "conflicts": r.conflicts, "uploaded": r.uploaded, "downloaded": r.downloaded }),
                Err(e) => json!({ "ok": false, "busy": matches!(e, Error::Busy), "error": e.to_string() }),
            }
        }
        _ => json!({ "error": format!("unknown sync call {method}") }),
    }
}

