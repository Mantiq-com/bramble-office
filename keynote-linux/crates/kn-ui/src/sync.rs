//! The suite's synced folder in the apps (kn-sync does the work): one account for Letters, Values
//! and Keydeck, entered in any of them. While sync is on and an app is open, the folder syncs on a
//! worker at start, 5 s after a document is saved into it, every minute (Notes' cadence) and on
//! Sync Now; kn-sync's lock keeps two apps from syncing at once. [`Sync::settings_ui`] is Settings'
//! Sync section, laid out like Notes'.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use egui::{vec2, RichText};
use kn_sync::{Config, Report, Status};

/// (for the apps' Android bridges: kn_sync::app_call)
pub use kn_sync;

use crate::theme;

/// After a save into the folder, how long to wait before syncing (saves come in bursts, and kn-sync
/// leaves files changed in the last 3 s for later).
const AFTER_SAVE_S: f64 = 5.0;
/// How often to sync while nothing is saved here (what changed elsewhere comes in).
const EVERY_S: f64 = 60.0;
/// Another app may change the shared account: read again this often.
const RELOAD_S: f64 = 2.0;

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn red() -> egui::Color32 {
    egui::Color32::from_rgb(0xd7, 0x3a, 0x2f)
}

/// Where file dialogs start while sync is on (kept by the app's [`Sync`]).
static DIALOG_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// This app's folder in the synced folder, while sync is on (for Open and Save dialogs).
pub fn dialog_dir() -> Option<PathBuf> {
    let d = DIALOG_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let _ = std::fs::create_dir_all(&d);
    d.is_dir().then_some(d)
}

/// The sync account, its status, and the worker that syncs.
pub struct Sync {
    /// this app's subfolder ("Letters", "Values", "Keydeck")
    app_folder: &'static str,
    pub cfg: Config,
    pub status: Status,
    running: Option<Receiver<Result<Report, String>>>,
    testing: Option<Receiver<Option<String>>>,
    tested: Option<Option<String>>,
    picking: Option<Receiver<Option<PathBuf>>>,
    /// a new folder chosen while the old one has files: (old, new), waiting for Move or Leave
    pending_move: Option<(PathBuf, PathBuf)>,
    moving: Option<Receiver<Result<kn_sync::Moved, String>>>,
    note: Option<(String, bool)>,
    saved_at: std::cell::Cell<Option<f64>>,
    started_at: Option<f64>,
    read_at: f64,
    cfg_stamp: Option<std::time::SystemTime>,
    /// scripted runs (snapshots, tests) never sync unless BRAMBLE_SYNC=1 asks
    automated: bool,
    /// set when a sync brought files in or moved some to the trash (an app showing a file list
    /// may read it again); the app clears it
    pub folder_changed: bool,
}

impl Sync {
    /// `app_folder`: one of [`kn_sync::APP_FOLDERS`]. `automated`: a scripted run.
    pub fn new(app_folder: &'static str, automated: bool) -> Sync {
        let cfg = Config::load();
        let status = Status::load(&kn_sync::data_dir());
        let s = Sync {
            app_folder,
            cfg,
            status,
            running: None,
            testing: None,
            tested: None,
            picking: None,
            pending_move: None,
            moving: None,
            note: None,
            saved_at: std::cell::Cell::new(None),
            started_at: None,
            read_at: now(),
            cfg_stamp: stamp(),
            automated: automated && std::env::var_os("BRAMBLE_SYNC").is_none(),
            folder_changed: false,
        };
        s.publish();
        s
    }

    /// The dialogs' folder follows the account.
    fn publish(&self) {
        *DIALOG_DIR.lock().unwrap_or_else(|e| e.into_inner()) = self.on().then(|| self.cfg.local_folder.join(self.app_folder));
    }

    pub fn running(&self) -> bool {
        self.running.is_some()
    }

    /// Sync is on and set up.
    pub fn on(&self) -> bool {
        self.cfg.on && self.cfg.ready()
    }

    /// Whether `path` is in the synced folder (for a cloud mark).
    pub fn is_synced(&self, path: &Path) -> bool {
        self.cfg.is_synced(path)
    }

    /// Where Open and Save dialogs start while sync is on: this app's folder in the synced folder.
    pub fn dialog_dir(&self) -> Option<PathBuf> {
        if !self.on() {
            return None;
        }
        let d = self.cfg.local_folder.join(self.app_folder);
        let _ = std::fs::create_dir_all(&d);
        d.is_dir().then_some(d)
    }

    /// A document was saved at `path`: synced a little later when it's in the folder.
    pub fn saved(&self, path: &Path) {
        if self.cfg.is_synced(path) {
            self.saved_at.set(Some(now()));
        }
    }

    fn save_cfg(&mut self) {
        match self.cfg.save() {
            Ok(()) => {
                self.cfg_stamp = stamp();
                self.publish();
            }
            Err(e) => self.note = Some((format!("The sync settings couldn’t be saved: {e}"), true)),
        }
    }

    /// Each frame: answers from the workers taken in, the next sync started when it's due.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.testing {
            if let Ok(r) = rx.try_recv() {
                self.tested = Some(r);
                self.testing = None;
            }
        }
        if let Some(rx) = &self.picking {
            match rx.try_recv() {
                Ok(p) => {
                    self.picking = None;
                    if let Some(p) = p {
                        self.folder_picked(p);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picking = None,
                Err(_) => {}
            }
        }
        if let Some(rx) = &self.moving {
            if let Ok(r) = rx.try_recv() {
                self.moving = None;
                self.note = Some(match r {
                    Ok(m) if m.left.is_empty() => (format!("Moved {} item{} to the new folder.", m.moved, if m.moved == 1 { "" } else { "s" }), false),
                    Ok(m) => (format!("Moved {}; left in the old folder because the new one has the same names: {}", m.moved, m.left.join(", ")), true),
                    Err(e) => (format!("Moving the files stopped: {e}"), true),
                });
                self.started_at = None;
            }
        }
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(r) => {
                    self.running = None;
                    self.status = Status::load(&kn_sync::data_dir());
                    match r {
                        Ok(rep) => self.folder_changed |= rep.changed_here(),
                        // (another app was syncing: try again shortly)
                        Err(e) if e == kn_sync::Error::Busy.to_string() => self.started_at = Some(now() - EVERY_S + AFTER_SAVE_S),
                        Err(_) => {}
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => self.running = None,
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        let t = now();
        // the account changed by another app: read again (unless it's being edited here)
        if t - self.read_at >= RELOAD_S {
            self.read_at = t;
            let s = stamp();
            if s != self.cfg_stamp && self.pending_move.is_none() && self.picking.is_none() {
                self.cfg_stamp = s;
                self.cfg = Config::load();
                self.status = Status::load(&kn_sync::data_dir());
                self.publish();
            }
        }
        if !self.on() || self.automated || self.pending_move.is_some() || self.moving.is_some() {
            return;
        }
        let due = match self.started_at {
            None => true,
            Some(s) => self.saved_at.get().is_some_and(|c| c > s && t - c >= AFTER_SAVE_S) || t - s >= EVERY_S,
        };
        if due {
            self.start(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }

    /// Sync Now (on a worker).
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.running.is_some() || !self.cfg.ready() {
            return;
        }
        let cfg = self.cfg.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(kn_sync::sync_now(&cfg).map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        self.running = Some(rx);
        self.started_at = Some(now());
    }

    fn test(&mut self, ctx: &egui::Context) {
        if self.testing.is_some() {
            return;
        }
        let cfg = self.cfg.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(kn_sync::test_connection(&cfg));
            ctx.request_repaint();
        });
        self.testing = Some(rx);
        self.tested = None;
    }

    #[cfg(not(target_os = "android"))]
    fn pick_folder(&mut self, ctx: &egui::Context) {
        if self.picking.is_some() {
            return;
        }
        let start = self.cfg.local_folder.parent().map(Path::to_path_buf).unwrap_or_else(kn_sync::documents_dir);
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::files::FileDialog::new().set_title("Choose the Synced Folder").set_directory(start).pick_folder());
            ctx.request_repaint();
        });
        self.picking = Some(rx);
    }

    #[cfg(target_os = "android")]
    fn pick_folder(&mut self, _ctx: &egui::Context) {}

    /// A new folder chosen: used from now on; when the old one has files, Move or Leave is asked.
    fn folder_picked(&mut self, new: PathBuf) {
        let old = self.cfg.local_folder.clone();
        if new == old {
            return;
        }
        if new.starts_with(&old) || old.starts_with(&new) {
            self.note = Some(("Choose a folder that isn’t inside the current one (or the other way round).".into(), true));
            return;
        }
        self.cfg.local_folder = new.clone();
        self.save_cfg();
        self.note = None;
        if has_files(&old) {
            self.pending_move = Some((old, new));
        }
    }

    /// Move (true) or leave (false) the old folder's files, after Change….
    fn answer_move(&mut self, ctx: &egui::Context, move_them: bool) {
        let Some((old, new)) = self.pending_move.take() else { return };
        if !move_them {
            self.note = Some((format!("The files stay in {}; the new folder gets the server’s copies.", old.display()), false));
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // (holding the sync lock, so no app syncs either folder meanwhile)
            let data = kn_sync::data_dir();
            let r = match kn_sync::try_lock(&data) {
                Some(_lock) => kn_sync::move_folder(&old, &new).map_err(|e| e.to_string()),
                None => Err("another app is syncing; choose the folder again in a moment".into()),
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.moving = Some(rx);
    }

    /// Settings' Sync section (scrolls when the window is short).
    pub fn settings_ui(&mut self, ui: &mut egui::Ui) {
        let h = (ui.ctx().content_rect().height() - 160.0).max(240.0);
        egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| self.section(ui));
    }

    fn section(&mut self, ui: &mut egui::Ui) {
        let lw = 130.0;
        let fw = (ui.available_width() - lw - 24.0).clamp(160.0, 371.0);
        let font = |s: f32| egui::FontId::proportional(s);
        let label = |ui: &mut egui::Ui, text: &str| {
            ui.allocate_ui_with_layout(vec2(lw, 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(text).font(font(13.0)).color(theme::TEXT()));
            });
        };
        let dim = |ui: &mut egui::Ui, text: &str, indent: f32| {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                ui.add(egui::Label::new(RichText::new(text).font(font(11.5)).color(theme::TEXT_DIM())).wrap());
            });
        };
        let ctx = ui.ctx().clone();
        let was_on = self.cfg.on;
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add_space(lw + 8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                changed |= theme::checkbox(ui, &mut self.cfg.on, RichText::new("Sync the Bramble folder with a WebDAV server").font(font(13.0))).changed();
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.set_max_width(fw);
                    ui.add(egui::Label::new(RichText::new("Letters, Values and Keydeck share this folder with your other computers through the server (Nextcloud, Koofr, a NAS…). Files outside it stay on this computer.").font(font(11.5)).color(theme::TEXT_DIM())).wrap());
                });
                ui.add_space(10.0);
            });
        });
        let on = self.cfg.on;
        ui.add_enabled_ui(on, |ui| {
            ui.horizontal(|ui| {
                label(ui, "Service:");
                theme::combo("kn-sync-preset").selected_text("Fill in the address for…").width(fw).show_ui(ui, |ui| {
                    for (name, url) in kn_sync::PRESETS {
                        if ui.selectable_label(false, *name).clicked() {
                            self.cfg.url = url.to_string();
                            changed = true;
                        }
                    }
                });
            });
            let mut field = |ui: &mut egui::Ui, name: &str, v: &mut String, hint: &str, password: bool| {
                ui.horizontal(|ui| {
                    label(ui, name);
                    changed |= ui.add(egui::TextEdit::singleline(v).password(password).hint_text(hint).desired_width(fw)).changed();
                });
            };
            field(ui, "Address:", &mut self.cfg.url, "https://…", false);
            field(ui, "User name:", &mut self.cfg.user, "", false);
            field(ui, "Password:", &mut self.cfg.password, "an app password, if the service has them", true);
            field(ui, "Server folder:", &mut self.cfg.remote_folder, kn_sync::DEFAULT_REMOTE, false);
            ui.horizontal(|ui| {
                label(ui, "Folder here:");
                ui.add(egui::Label::new(RichText::new(self.cfg.local_folder.display().to_string()).font(font(12.0)).color(theme::TEXT())).truncate());
            });
            ui.horizontal(|ui| {
                ui.add_space(lw + 8.0);
                let busy = self.running() || self.moving.is_some() || self.pending_move.is_some();
                if ui.add_enabled(!busy && self.picking.is_none(), egui::Button::new(RichText::new("Change…").font(font(13.0))).min_size(vec2(90.0, 24.0))).clicked() {
                    self.pick_folder(&ctx);
                }
                if ui.add(egui::Button::new(RichText::new("Show in File Manager").font(font(13.0))).min_size(vec2(130.0, 24.0))).clicked() {
                    let _ = std::fs::create_dir_all(&self.cfg.local_folder);
                    crate::open_url(&self.cfg.local_folder.to_string_lossy());
                }
            });
            if let Some((old, new)) = self.pending_move.clone() {
                dim(ui, &format!("Move the documents from {} to {}? Nothing is written over: names the new folder already has stay where they are.", old.display(), new.display()), lw + 14.0);
                ui.horizontal(|ui| {
                    ui.add_space(lw + 8.0);
                    if ui.button(RichText::new("Move Files").font(font(13.0))).clicked() {
                        self.answer_move(&ctx, true);
                    }
                    if ui.button(RichText::new("Leave Them There").font(font(13.0))).clicked() {
                        self.answer_move(&ctx, false);
                    }
                });
            }
            if self.moving.is_some() {
                dim(ui, "Moving the files…", lw + 14.0);
            }
            if let Some((n, bad)) = &self.note {
                let (n, bad) = (n.clone(), *bad);
                ui.horizontal(|ui| {
                    ui.add_space(lw + 14.0);
                    ui.add(egui::Label::new(RichText::new(n).font(font(11.5)).color(if bad { red() } else { theme::TEXT_DIM() })).wrap());
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(lw + 8.0);
                let ready = self.cfg.ready();
                let testing = self.testing.is_some();
                if ui.add_enabled(ready && !testing, egui::Button::new(RichText::new(if testing { "Testing…" } else { "Test Connection" }).font(font(13.0)))).clicked() {
                    self.test(&ctx);
                }
                let busy = self.running() || self.pending_move.is_some() || self.moving.is_some();
                if ui.add_enabled(ready && !busy, egui::Button::new(RichText::new(if self.running() { "Syncing…" } else { "Sync Now" }).font(font(13.0)))).clicked() {
                    self.start(&ctx);
                }
            });
            if let Some(t) = &self.tested {
                ui.horizontal(|ui| {
                    ui.add_space(lw + 8.0);
                    match t {
                        None => ui.label(RichText::new("The server answered: it works.").font(font(12.0)).color(theme::TEXT_DIM())),
                        Some(e) => ui.vertical(|ui| {
                            ui.set_max_width(fw);
                            ui.add(egui::Label::new(RichText::new(e).font(font(12.0)).color(red())).wrap())
                        }).response,
                    };
                });
            }
            ui.horizontal(|ui| {
                label(ui, "Last sync:");
                let text = if self.running() {
                    "Syncing…".to_string()
                } else {
                    let when = self.status.last_sync.map(ago).unwrap_or_else(|| "Never".into());
                    if self.status.summary.is_empty() { when } else { format!("{when} — {}", self.status.summary) }
                };
                let col = if self.status.failed && !self.running() { red() } else { theme::TEXT() };
                ui.vertical(|ui| {
                    ui.set_max_width(fw);
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(text).font(font(13.0)).color(col)).wrap());
                });
            });
            let data = kn_sync::data_dir();
            dim(ui, "Sync never erases: deleted or replaced files are kept 30 days in the trash (here, and .bramble-trash on the server); when both sides changed a document, both are kept.", lw + 14.0);
            ui.horizontal(|ui| {
                ui.add_space(lw + 8.0);
                if ui.button(RichText::new("Show Trash").font(font(13.0))).clicked() {
                    let t = data.join("trash");
                    let _ = std::fs::create_dir_all(&t);
                    crate::open_url(&t.to_string_lossy());
                }
                if ui.button(RichText::new("Show Log").font(font(13.0))).clicked() {
                    let l = kn_sync::log_path(&data);
                    if !l.exists() {
                        let _ = std::fs::create_dir_all(&data);
                        let _ = std::fs::write(&l, "");
                    }
                    crate::open_url(&l.to_string_lossy());
                }
            });
        });
        if changed {
            self.tested = None;
            // (turned on: the first sync starts now)
            if self.cfg.on && !was_on {
                self.started_at = None;
            }
            self.save_cfg();
        }
    }
}

/// When the shared account file was last written.
fn stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(Config::path()).and_then(|m| m.modified()).ok()
}

/// Whether a folder holds any files (empty app folders don't count).
fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| if e.path().is_dir() { has_files(&e.path()) } else { !e.file_name().to_string_lossy().starts_with('.') })
}

/// "Just now", "5 minutes ago", "3 hours ago", else the date.
fn ago(t: f64) -> String {
    let s = (now() - t).max(0.0);
    match s {
        s if s < 60.0 => "Just now".into(),
        s if s < 3600.0 => format!("{} minute{} ago", (s / 60.0) as u64, if (s / 60.0) as u64 == 1 { "" } else { "s" }),
        s if s < 86_400.0 => format!("{} hour{} ago", (s / 3600.0) as u64, if (s / 3600.0) as u64 == 1 { "" } else { "s" }),
        _ => {
            let days = (t / 86_400.0).floor() as i64;
            let (y, m, d) = civil(days);
            format!("{y:04}-{m:02}-{d:02}")
        }
    }
}

fn civil(days: i64) -> (i64, u32, u32) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_well() {
        assert_eq!(ago(now()), "Just now");
        assert_eq!(ago(now() - 120.0), "2 minutes ago");
        assert_eq!(ago(now() - 3700.0), "1 hour ago");
        assert_eq!(ago(0.0), "1970-01-01");
    }

    #[test]
    fn the_section_draws() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/kn-ui-sync-test");
        // SAFETY: tests in this module run in one thread before anything reads the variable
        unsafe { std::env::set_var("BRAMBLE_SYNC_HOME", &dir) };
        let mut s = Sync::new("Letters", true);
        s.cfg.on = true;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            s.settings_ui(ui);
            s.tick(ui.ctx());
        });
        out.textures_delta.clear();
        assert!(!s.running());
        assert_eq!(s.dialog_dir(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
