//! Keydeck's look as a library, so Numdeck (numbers-linux) can share it: `theme` (colours,
//! colour themes, controls), `glass` (liquid glass, translucent panes, classic look), `icons`
//! (toolbar and inspector icons), `snap` (alignment guides: snapping while moving / resizing,
//! equal spacing and sizes) and `winframe` (the window frame and title bar).
#![allow(non_snake_case)]

#[cfg(target_os = "android")]
pub mod android;
#[cfg(any(target_arch = "wasm32", test))]
pub mod web;
pub mod capsule;
pub mod recovery;
pub mod cellfmt;
pub mod celltext;
pub mod chartdata;
pub mod chartpicker;
pub mod chartpanes;
pub mod clipboard;
pub mod colors;
pub mod contenthub;
pub mod files;
pub mod form;
pub mod glass;
pub mod gpu;
pub mod media;
pub mod mic;
pub mod icons;
pub mod keys;
pub mod lite;
pub mod press;
pub mod scale;
pub mod snap;
pub mod spell;
#[cfg(feature = "sync")]
pub mod sync;
pub mod shapelib;
pub mod tbcustom;
pub mod tblabels;
pub mod theme;
pub mod touch;
pub mod update;
pub mod welcome;
pub mod typing;
pub mod usertheme;
pub mod winframe;

/// First thing in every app's update, once per frame: tooltips off while using a finger; no
/// shadows or animations with effects reduced (lite::frame); on
/// Android, files picked in the system picker (they arrive as dropped files) and the on-screen
/// keyboard.
pub fn begin_frame(ctx: &egui::Context) {
    // first: a Settings > Shortcuts field waiting for keys takes the press before any shortcut
    keys::begin_frame(ctx);
    touch::frame(ctx);
    lite::frame(ctx);
    #[cfg(target_os = "android")]
    android::frame(ctx);
    let _ = ctx;
}

/// An app's own text editor (not an egui text field) is taking typing this frame: on Android
/// the on-screen keyboard shows while it is.
pub fn typing(ctx: &egui::Context) {
    #[cfg(target_os = "android")]
    android::typing(ctx);
    let _ = ctx;
}

/// The pointer is over a window, popover or menu (anything above the panels): canvases leave
/// the scroll wheel and pinch to it then.
pub fn pointer_over_window(ctx: &egui::Context) -> bool {
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return false };
    ctx.layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background)
}

/// A Settings-style window that always fits inside the app's window: centred, never wider than
/// the window (`width` when there's room, narrower on a phone), its contents scrolling when they
/// are taller than the window. `body` draws the contents.
pub fn fitted_window<R>(ctx: &egui::Context, title: &str, open: &mut bool, width: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    fitted_window_with(ctx, title, title, true, open, width, body)
}

/// `fitted_window` with its own id (so its title can change, as macOS Settings windows name the
/// pane shown), and whether Escape closes it (macOS Settings windows don't).
pub fn fitted_window_with<R>(ctx: &egui::Context, id: &str, title: &str, escape_closes: bool, open: &mut bool, width: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    // (inside the window's own edge, not out in its shadow margin)
    let area = crate::winframe::inner_rect(ctx).shrink(8.0);
    // (the content's width: room left for the window's own margins and outline on each side)
    let m = ctx.global_style().spacing.window_margin.sum().x + 4.0;
    let w = width.min(area.width() - m).max(200.0);
    // (the title bar and frame take ~50 points; the rest scrolls)
    let body_h = (area.height() - 60.0).max(120.0);
    let mut close = false;
    let out = egui::Window::new(title)
        .id(egui::Id::new(("fitted-window", id)))
        // (its own header, not egui's title bar: egui sized that from the last frame's content, so
        // on some widths it stopped short of the frame and the × sat inside the edge)
        .title_bar(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(area.center())
        .constrain_to(area)
        .collapsible(false)
        .resizable(false)
        .min_width(w)
        .max_width(w)
        .show(ctx, |ui| {
            ui.set_width(w);
            let (r, _) = ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::hover());
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(16.0), crate::theme::TEXT());
            // (the × as Post's own window buttons sit: an 11 pt circle whose edge is 14 pt in
            // from the window's right edge, measured from the frame, not from the content)
            let edge_r = r.right() + ui.style().spacing.window_margin.right as f32;
            let x = egui::Rect::from_center_size(egui::pos2(edge_r - CLOSE_INSET - 11.0, r.center().y), egui::vec2(22.0, 22.0));
            let xr = ui.interact(x, ui.id().with("fitted-close"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if xr.hovered() {
                ui.painter().circle_filled(x.center(), 11.0, crate::usertheme::color("control-hover-bg", crate::theme::gray(0x44)));
            }
            let (c, k) = (x.center(), 4.5);
            let st = egui::Stroke::new(1.5, crate::theme::TEXT_DIM());
            ui.painter().line_segment([c + egui::vec2(-k, -k), c + egui::vec2(k, k)], st);
            ui.painter().line_segment([c + egui::vec2(-k, k), c + egui::vec2(k, -k)], st);
            // (Esc is a shortcut field's while it waits for keys: keys::recording)
            close |= xr.clicked() || (escape_closes && !crate::keys::recording(ctx) && ui.input(|i| i.key_pressed(egui::Key::Escape)));
            // (the hairline from the content's left edge to its right: the same inset each side)
            hairline(ui, r.x_range());
            // (a floating scroll bar, over the content as on macOS / iOS: it adds no width)
            ui.spacing_mut().scroll.floating = true;
            // (as tall as its content was last frame, up to the window's height: a scroll area
            // in an egui window otherwise stays at the window's first size, 420 points, and cut
            // off taller contents that fit)
            let tall_id = ui.id().with("fitted-content-h");
            let max_h = body_h - 40.0;
            let last: f32 = ui.ctx().data(|d| d.get_temp(tall_id)).unwrap_or(0.0);
            let out = egui::ScrollArea::vertical().max_height(max_h).min_scrolled_height(last.min(max_h)).auto_shrink([false, true]).show(ui, |ui| body(ui));
            let h = out.content_size.y;
            if (h - last).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(tall_id, h));
                ui.ctx().request_repaint();
            }
            out.inner
        })
        .and_then(|r| r.inner);
    if close {
        *open = false;
    }
    out
}

/// The ×'s circle's inset from a fitted window's right edge (Post's window buttons: 14 pt).
pub const CLOSE_INSET: f32 = 14.0;

/// A full-width hairline across `x` (a fitted window's dividers: drawn, not egui's separator,
/// so its ends sit exactly where asked whatever the content does later in the frame).
pub fn hairline(ui: &mut egui::Ui, x: egui::Rangef) {
    let (sr, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 9.0), egui::Sense::hover());
    let px = 1.0 / ui.ctx().pixels_per_point();
    ui.painter().hline(x, (sr.center().y / px).round() * px + px / 2.0, egui::Stroke::new(px.max(1.0), ui.visuals().widgets.noninteractive.bg_stroke.color));
}

/// A Settings pane's two columns (labels, then their controls); narrower than a phone's width,
/// each label sits above its control instead, so nothing runs off the edge. Use as egui::Grid:
/// rows end with `ui.end_row()`.
pub fn settings_grid<R>(ui: &mut egui::Ui, id: &str, spacing: [f32; 2], body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if ui.available_width() < 470.0 {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = spacing[1].max(4.0);
            body(ui)
        })
        .inner
    } else {
        egui::Grid::new(id).num_columns(2).spacing(spacing).show(ui, body).inner
    }
}

/// A helper program run without a console window popping up (Windows; elsewhere as it is).
pub fn no_console(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The system's "open this" command for a web address, file or folder (xdg-open on Linux,
/// open on macOS, start on Windows), ready to spawn.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_command(target: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]).arg(target).creation_flags(0x0800_0000);
        c
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(target);
        c
    }
}

/// Opens a web address (or file) with the system's default app, in the background.
pub fn open_url(url: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        web::open_url(url);
        return;
    }
    #[cfg(target_os = "android")]
    if android::open_url(url) {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let url = url.to_string();
        std::thread::spawn(move || {
            use std::process::Stdio;
            let _ = open_command(&url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        });
    }
}

/// Bramble Office's donation page (the app menu's Support Development…).
pub const DONATE_URL: &str = "https://www.paypal.com/donate/?hosted_button_id=5EP8EM86U9P7Q";

/// The command line without what macOS adds on its own: Finder starts an app with
/// `-psn_0_12345` on older macOS (Catalina, and a first launch after download), which must never
/// be taken for a file to open.
pub fn args() -> Vec<String> {
    std::env::args().filter(|a| !a.starts_with("-psn_")).collect()
}

/// Windows: the folders the apps keep things in (settings, recent files, My Shapes, themes)
/// come from HOME and the XDG variables, which Windows doesn't set. Before anything else runs,
/// point them at the usual places: settings and themes in %APPDATA%, caches in %LOCALAPPDATA%.
pub fn windows_folders() {
    #[cfg(target_os = "windows")]
    {
        let set = |k: &str, v: Option<std::ffi::OsString>| {
            if std::env::var_os(k).is_none()
                && let Some(v) = v
            {
                // (at the start of main, before any other thread exists)
                unsafe { std::env::set_var(k, v) };
            }
        };
        set("HOME", std::env::var_os("USERPROFILE"));
        set("XDG_CONFIG_HOME", std::env::var_os("APPDATA"));
        set("XDG_DATA_HOME", std::env::var_os("APPDATA"));
        set("XDG_CACHE_HOME", std::env::var_os("LOCALAPPDATA"));
    }
}
