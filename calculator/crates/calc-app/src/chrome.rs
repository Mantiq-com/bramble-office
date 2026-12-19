//! The window's own frame, the suite's (Notes' and Letters' chrome.rs): the desktop's window
//! buttons in the title row, the title row as a drag area, the edges for resizing, and the
//! soft shadow and rounded corners from kn_ui::winframe.

use crate::app::App;
use calc_core::layout::{Desk, DESK_TITLE};
use egui::{pos2, vec2, Color32, Rect, Sense, Stroke};
use kn_ui::winframe::ButtonLayout;

/// Each window button's slot and its step along the row (the suite's: 30 + 2).
const SLOT: f32 = 30.0;
const STEP: f32 = 32.0;
/// The buttons' distance from the window's side.
const EDGE: f32 = 8.0;

/// The width the window buttons take on each side of the title row.
pub fn desk(b: &ButtonLayout) -> Desk {
    let w = |n: usize| if n == 0 { 0.0 } else { EDGE + n as f32 * STEP - 2.0 };
    Desk { left: w(b.left.len()), right: w(b.right.len()) }
}

/// The transparent margin round the window now (0 when maximized or tiled).
pub fn margin() -> f32 {
    if kn_ui::winframe::system_title_bar() {
        0.0
    } else {
        kn_ui::winframe::margin()
    }
}

/// Presses on the title row's empty parts move the window. Call it before the toolbar's and the
/// keys' own widgets, which then take their clicks.
pub fn drag_area(app: &mut App, ui: &mut egui::Ui, win: Rect) {
    let row = Rect::from_min_size(win.min, vec2(win.width(), DESK_TITLE));
    let r = ui.interact(row, ui.scope_id().with("titlebar-drag"), Sense::click());
    let press = r.hovered() && ui.input(|i| i.pointer.primary_pressed());
    if press {
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        if now - app.title_press_at < 0.4 {
            // (double-click: maximize, as the suite's title bars do)
            app.title_press_at = -1.0;
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else {
            app.title_press_at = now;
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }
}

/// The window buttons, in the desktop's order (GNOME's button-layout), drawn as the suite's:
/// 22 pt circles, a little lighter when hovered, with thin glyphs.
pub fn buttons(app: &App, ui: &mut egui::Ui, win: Rect, light: bool) {
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let cy = win.top() + DESK_TITLE / 2.0;
    let (bg, hover, fg) = if light {
        (Color32::from_black_alpha(22), Color32::from_black_alpha(40), Color32::from_gray(40))
    } else {
        (Color32::from_white_alpha(26), Color32::from_white_alpha(46), Color32::from_gray(235))
    };
    let draw = |ui: &mut egui::Ui, what: &str, r: Rect| {
        let resp = ui.interact(r, ui.scope_id().with(("winbtn", what.to_string())), Sense::click());
        let c = r.center();
        let p = ui.painter();
        p.circle_filled(c, 11.0, kn_ui::usertheme::color(if resp.hovered() { "control-hover-bg" } else { "control-bg" }, if resp.hovered() { hover } else { bg }));
        let st = Stroke::new(1.3, fg);
        match what {
            "minimize" => {
                p.line_segment([c + vec2(-4.0, 0.0), c + vec2(4.0, 0.0)], st);
            }
            "maximize" => {
                p.rect_stroke(Rect::from_center_size(c, vec2(8.0, 8.0)), 1.0, st, egui::StrokeKind::Middle);
            }
            _ => {
                p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], st);
                p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], st);
            }
        }
        if resp.clicked() {
            match what {
                "minimize" => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                "maximize" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
    };
    let mut x = win.right() - EDGE;
    for what in app.buttons.right.iter().rev() {
        draw(ui, what, Rect::from_min_max(pos2(x - SLOT, cy - SLOT / 2.0), pos2(x, cy + SLOT / 2.0)));
        x -= STEP;
    }
    let mut x = win.left() + EDGE;
    for what in &app.buttons.left {
        draw(ui, what, Rect::from_min_max(pos2(x, cy - SLOT / 2.0), pos2(x + SLOT, cy + SLOT / 2.0)));
        x += STEP;
    }
}

/// Without system decorations the window's edges are ours: resize cursors near them, and the
/// press goes to the compositor to resize (Notes' window_edges).
pub fn edges(ctx: &egui::Context, r: Rect) {
    use egui::viewport::ResizeDirection as D;
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    if std::env::var_os("CALC_TRACE").is_some() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
        eprintln!("trace: pointer {p:?} content {:?}", ctx.content_rect());
    }
    let m = 6.0;
    if !r.expand(12.0).contains(p) {
        return;
    }
    let (l, rt, t, b) = (p.x - r.min.x < m, r.max.x - p.x < m, p.y - r.min.y < m, r.max.y - p.y < m);
    let dir = match (l, rt, t, b) {
        (true, _, true, _) => Some(D::NorthWest),
        (_, true, true, _) => Some(D::NorthEast),
        (true, _, _, true) => Some(D::SouthWest),
        (_, true, _, true) => Some(D::SouthEast),
        (true, ..) => Some(D::West),
        (_, true, ..) => Some(D::East),
        (_, _, true, _) => Some(D::North),
        (_, _, _, true) => Some(D::South),
        _ => None,
    };
    if std::env::var_os("CALC_TRACE").is_some() && ctx.input(|i| i.pointer.primary_pressed()) {
        eprintln!("trace: press at {p:?} window {r:?} edge {dir:?}");
    }
    let Some(dir) = dir else { return };
    ctx.set_cursor_icon(match dir {
        D::North | D::South => egui::CursorIcon::ResizeVertical,
        D::East | D::West => egui::CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
        _ => egui::CursorIcon::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}
