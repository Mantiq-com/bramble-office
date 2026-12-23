//! Autosave and crash recovery in Letters (the suite's shared part: kn_ui::recovery).
//!
//! - Every open document, named or untitled, has a recovery copy while it has unsaved changes:
//!   written a moment after typing stops (and at least every half minute while it goes on),
//!   removed when it's saved or closed.
//! - A document with a Letters file is also saved into that file after a pause (Word documents
//!   as Word files), a version kept at most every ten minutes for File > Revert To.
//! - At launch, copies a Letters that didn't close left behind open again, marked
//!   "(Recovered)".
//! - An error inside a frame doesn't close the window: the copy is written at once.

use std::collections::HashMap;
use web_time::{Duration, Instant};

use kn_ui::recovery as rec;

use crate::app::{App, WordMode};

const APP: &str = "letters";
/// A named document is saved into its file after this long without a change.
const SAVE_IDLE: Duration = Duration::from_secs(5);
/// Autosaves keep a version of the file at most this often.
const VERSION_EVERY: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct State {
    ticker: rec::Ticker,
    /// Session -> when its file last kept a version (autosave in place).
    versioned: HashMap<u64, Instant>,
}

fn on(app: &App) -> bool {
    rec::enabled(APP, app.automated)
}

/// Each frame: the active document's recovery copy, and its autosave in place, when due.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    if !on(app) {
        return;
    }
    let dirty = app.doc().is_some_and(|d| d.dirty);
    if app.recovery.ticker.due(APP, ctx, app.version, dirty) {
        write(app);
    }
    if !dirty {
        return;
    }
    let idle = rec::idle(APP);
    let save_idle = if idle < rec::IDLE { idle } else { SAVE_IDLE };
    match app.recovery.ticker.since_change() {
        Some(t) if t >= save_idle && !crate::tables::editing() => save_in_place(app),
        Some(_) => ctx.request_repaint_after(save_idle),
        None => {}
    }
}

/// Write the active document's recovery copy now.
pub fn write(app: &mut App) {
    if !on(app) {
        return;
    }
    let name = app.title();
    let (path, word) = match &app.word {
        Some(wm) => (Some(wm.path.clone()), Some(wm.hybrid)),
        None => (app.doc().and_then(|d| d.path.clone()), None),
    };
    let Some(w) = app.wb.as_mut() else { return };
    if !w.doc.dirty {
        return;
    }
    let session = w.session;
    let snap = w.snapshot();
    let extra = [("word", u8::from(word.is_some()).to_string()), ("hybrid", u8::from(word.unwrap_or(true)).to_string())];
    rec::write(APP, session, "pages", &name, path.as_deref(), &extra, move |p| snap.write(p).is_ok());
}

/// A tab about to be left: its pending copy written first.
pub fn flush(app: &mut App) {
    if app.recovery.ticker.take_pending() {
        write(app);
    }
}

/// A document saved or closed: its recovery copy goes.
pub fn discard(session: u64) {
    rec::discard(APP, session);
}

/// Autosave a named document into its own file.
fn save_in_place(app: &mut App) {
    let Some(w) = app.wb.as_ref() else { return };
    let session = w.session;
    let due = app.recovery.versioned.get(&session).is_none_or(|t| t.elapsed() >= VERSION_EVERY);
    if let Some(WordMode { path, hybrid }) = app.word.clone() {
        if due && path.exists() {
            crate::fileops::keep_version(&path);
            app.recovery.versioned.insert(session, Instant::now());
        }
        crate::text::finish_typing(app);
        let Some(w) = app.wb.as_mut() else { return };
        match pg_core::wordmode::save_docx(w, &path, hybrid) {
            Ok(()) => {
                w.doc.dirty = false;
                discard(session);
            }
            Err(e) => app.notify(format!("Couldn't save {}: {e}", path.display())),
        }
        return;
    }
    let Some(path) = w.doc.path.clone() else { return };
    // (only Letters' own documents)
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pages")) {
        return;
    }
    if due && path.exists() {
        crate::fileops::keep_version(&path);
        app.recovery.versioned.insert(session, Instant::now());
    }
    crate::text::finish_typing(app);
    let Some(w) = app.wb.as_mut() else { return };
    match w.save_as(&path) {
        Ok(()) => discard(session),
        Err(e) => app.notify(format!("Couldn't save {}: {e}", path.display())),
    }
}

/// An error caught inside a frame: the document's copy written at once, a word to the user.
pub fn after_error(app: &mut App) {
    let first = app.recovery.ticker.error();
    write(app);
    if first {
        app.notify(rec::ERROR_NOTICE);
    }
}

/// Checks: LETTERS_TEST_PANIC makes a frame fail once (the guard keeps the window).
pub fn test_panic(app: &App) {
    rec::test_panic(APP, app.doc().is_some_and(|d| d.dirty));
}

/// At launch: documents a Letters that didn't close left unsaved, each opened again in a tab,
/// unsaved, as it was (its own file, or "(Recovered)").
pub fn restore(app: &mut App) {
    if !on(app) {
        return;
    }
    let found = rec::stale(APP, "letters", "pages");
    if found.is_empty() {
        return;
    }
    app.chooser = false;
    for f in &found {
        crate::tabs::open_in_tab(app, &f.copy);
        let word = (f.extra.get("word").map(String::as_str) == Some("1")).then(|| f.extra.get("hybrid").map(String::as_str) != Some("0"));
        let Some(w) = app.wb.as_mut() else { continue };
        w.doc.path = None;
        w.doc.dirty = true;
        match (&f.path, word) {
            (Some(p), Some(hybrid)) => {
                w.word_layout = true;
                app.word = Some(WordMode { path: p.clone(), hybrid });
                app.untitled_name = None;
            }
            (Some(p), None) => {
                w.doc.path = Some(p.clone());
                app.untitled_name = None;
            }
            (None, _) => {
                app.word = None;
                app.untitled_name = Some(format!("{} (Recovered)", if f.name.is_empty() { "Untitled" } else { &f.name }));
            }
        }
        if let Some(w) = app.wb.as_ref() {
            rec::adopt(APP, w.session, f);
        }
        app.changed();
    }
    app.notify(rec::recovered_notice("Letters", found.len()));
}
