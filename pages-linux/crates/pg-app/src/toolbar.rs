//! The window toolbar and View > Customize Toolbar… (Pages 15.4; Keydeck's toolbar.rs with
//! Pages' items): the toolbar holds a list of items chosen by the user (saved in the
//! settings, not in the document), shown as icons, icons with labels or labels only. Items
//! next to each other share a capsule; spaces separate capsules and flexible spaces take the
//! room left over. While the Customize sheet is open, items are dragged in from it, moved along
//! the toolbar or dragged off it; otherwise Ctrl-drag (Numbers' ⌘-drag) moves or removes them.

use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense};
use kn_ui::icons::{draw, Icon};
use kn_ui::tbcustom::{self, Entry, Look, Spec};
use kn_ui::{capsule, theme};

use crate::app::{App, InspMode};

pub const VIEW: &str = "View";
pub const ZOOM: &str = "Zoom";
pub const SPACE: &str = "Space";
pub const FLEX: &str = "FlexibleSpace";

/// One toolbar item: our identifier (saved in the settings), label, tooltip, icon and the menu
/// command it runs (None: a popover or an action of its own).
pub struct Def {
    pub id: &'static str,
    pub label: &'static str,
    pub tip: &'static str,
    pub icon: Icon,
    pub command: Option<&'static str>,
}

const fn d(id: &'static str, label: &'static str, tip: &'static str, icon: Icon, command: Option<&'static str>) -> Def {
    Def { id, label, tip, icon, command }
}

/// Every item, in the Customize sheet's order (Pages 15.4's palette, without its Apple
/// services: Collaborate, Writing Tools and Apple Intelligence).
pub const ITEMS: &[Def] = &[
    d(VIEW, "View", "Choose what to show or hide while creating a document.", Icon::Sidebar, None),
    d(ZOOM, "Zoom", "Click to enlarge or reduce the view of the document.", Icon::ChevronDown, None),
    d("Menus", "Menus", "All the menus.", Icon::Menu, None),
    d("Undo", "Undo", "Undo the last change.", Icon::Undo, Some("Undo")),
    d("Redo", "Redo", "Redo what was undone.", Icon::Redo, Some("Redo")),
    d("AddPage", "Add Page", "Add a page to this document.", Icon::AddPage, None),
    d("Insert", "Insert", "Choose an item to add to this document.", Icon::InsertText, None),
    d("Table", "Table", "Choose a table to add to this document.", Icon::Table, None),
    d("Chart", "Chart", "Choose a chart to add to this document.", Icon::Chart, None),
    d("Text", "Text", "Add a text box to this document.", Icon::Text, None),
    d("Shape", "Shape", "Choose a shape or line to add to this document.", Icon::Shape, None),
    d("Media", "Media", "Choose an image to add to this document.", Icon::Media, None),
    d("Comment", "Comment", "Add a comment to the selected text.", Icon::Comment, None),
    d("Share", "Share", "Share this document (not available on Linux).", Icon::Share, None),
    d("Format", "Format", "Show or hide format and style options.", Icon::Format, None),
    d("Document", "Document", "Show or hide document setup options.", Icon::Document, None),
    d("TrackChanges", "Track Changes", "Turn change tracking on or off.", Icon::TrackChanges, Some("Track Changes")),
    d("Forward", "Forward", "Move selected objects forward one layer.", Icon::LayerForward, Some("Bring Forward")),
    d("Backward", "Backward", "Move selected objects backward one layer.", Icon::LayerBackward, Some("Send Backward")),
    d("Front", "Front", "Move selected objects to the front layer.", Icon::LayerFront, Some("Bring to Front")),
    d("Back", "Back", "Move selected objects to the back layer.", Icon::LayerBack, Some("Send to Back")),
    d("FlipHorizontal", "Flip Horizontal", "Flip the object horizontally.", Icon::FlipH, Some("Flip Horizontally")),
    d("FlipVertical", "Flip Vertical", "Flip the object vertically.", Icon::FlipV, Some("Flip Vertically")),
    d("Group", "Group", "Combine the selected objects into a single object.", Icon::Group, Some("Group")),
    d("Ungroup", "Ungroup", "Ungroup selected objects.", Icon::Ungroup, Some("Ungroup")),
    d("Bigger", "Bigger", "Make selected text one size larger.", Icon::Bigger, Some("Font > Bigger")),
    d("Smaller", "Smaller", "Make selected text one size smaller.", Icon::Smaller, Some("Font > Smaller")),
    d("Superscript", "Superscript", "Make selected text a superscript.", Icon::Superscript, Some("Baseline > Superscript")),
    d("Subscript", "Subscript", "Make selected text a subscript.", Icon::Subscript, Some("Baseline > Subscript")),
    d("CopyStyle", "Copy Style", "Copy the attributes of the selected text or object.", Icon::CopyStyle, Some("Copy Style")),
    d("PasteStyle", "Paste Style", "Paste the copied attributes to the selected text or object.", Icon::PasteStyle, Some("Paste Style")),
    d("Guides", "Guides", "Hide alignment guides.", Icon::Guides, Some("Guides > Hide Guides")),
    d("Mask", "Mask", "Change how much of the image is visible.", Icon::Mask, Some("Image > Edit Mask")),
    d("Lock", "Lock", "Lock selected objects to prevent editing.", Icon::Lock, Some("Lock")),
    d("Unlock", "Unlock", "Unlock selected objects to allow editing.", Icon::Unlock, Some("Unlock")),
    d("Fonts", "Fonts", "Show or hide the Font window.", Icon::Fonts, Some("Font > Show Fonts")),
    d("Link", "Link", "Add a link to a webpage to the selected text or object.", Icon::Link, Some("Add Link > Webpage")),
    d("Find", "Find", "Show Find & Replace.", Icon::Search, Some("Find > Find…")),
    d("WordCount", "Word Count", "Show the word count.", Icon::WordCount, Some("Show Word Count")),
    d("Print", "Print", "Print the document.", Icon::Print, Some("Print…")),
    d("Colors", "Colors", "Show the Colors window.", Icon::Palette, Some("Show Colors")),
    d(SPACE, "Space", "", Icon::Overflow, None),
    d(FLEX, "Flexible Space", "", Icon::Overflow, None),
];

/// Pages' default set (UI-GEOMETRY: View, title, Add Page, Insert … Media, Zoom, Comment, Share,
/// Format | Document).
pub const DEFAULT: &[&str] = &[VIEW, FLEX, "AddPage", "Insert", SPACE, "Table", "Chart", "Text", "Shape", "Media", SPACE, ZOOM, SPACE, "Comment", SPACE, "Share", SPACE, "Format", "Document"];

pub fn def(id: &str) -> Option<&'static Def> {
    ITEMS.iter().find(|d| d.id == id)
}

/// Spaces, and the gaps opened while dragging (kn_ui::tbcustom).
pub(crate) fn is_space(id: &str) -> bool {
    id == SPACE || id == FLEX || tbcustom::gap_w(id).is_some()
}

/// The toolbar's items from the settings (the default set when none are saved).
pub fn items(app: &App) -> Vec<String> {
    let s = app.settings.toolbar_items.trim();
    if s.is_empty() {
        return DEFAULT.iter().map(|s| s.to_string()).collect();
    }
    let mut out: Vec<String> = Vec::new();
    for id in s.split(',').map(str::trim).filter(|id| def(id).is_some()) {
        if is_space(id) || !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out
}

pub(crate) fn set_items(app: &mut App, list: &[String]) {
    let is_default = list.len() == DEFAULT.len() && list.iter().zip(DEFAULT).all(|(a, b)| a == b);
    app.settings.toolbar_items = if is_default { String::new() } else { list.join(",") };
    app.settings.save();
}

pub struct TbState {
    /// View > Customize Toolbar… is open.
    pub customizing: bool,
    /// Customize Toolbar: dragging, the gaps, the sheet (the suite's, kn_ui::tbcustom).
    pub custom: tbcustom::Custom,
}

impl Default for TbState {
    fn default() -> Self {
        TbState { customizing: false, custom: tbcustom::Custom::default() }
    }
}

/// The toolbar's height for the display mode (labels under the icons need more room).
pub fn height(app: &App) -> f32 {
    if app.settings.toolbar_mode == 1 {
        66.0
    } else {
        52.0
    }
}

fn label_font() -> FontId {
    FontId::proportional(11.0)
}

fn centered(p: &egui::Painter, at: Pos2, text: &str, font: FontId, col: Color32) {
    p.text(at, Align2::CENTER_CENTER, text, font, col);
}

/// Width of an entry (spaces: their minimum).
fn entry_width(ui: &egui::Ui, id: &str, mode: u8, alone: bool, customizing: bool) -> f32 {
    if let Some(w) = tbcustom::gap_w(id) {
        return w;
    }
    // (on top of the 8 px between capsules; while customizing wide enough to see and grab)
    if id == SPACE {
        return if customizing { tbcustom::SPACE_W - 8.0 } else { 8.0 };
    }
    if id == FLEX {
        return if customizing { tbcustom::FLEX_MIN_W - 8.0 } else { 0.0 };
    }
    let text_w = |s: &str, size: f32| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE).size().x);
    let label = def(id).map(|d| d.label).unwrap_or("");
    match (id, mode) {
        (ZOOM, _) => 76.0,
        (_, 3) => text_w(label, 13.0) + 20.0,
        _ if alone => capsule::SOLO_W,
        _ => 40.0,
    }
}

/// Whether an item can be used now (items that don't apply to the selection are greyed).
pub(crate) fn enabled(app: &App, id: &str) -> bool {
    match id {
        "Share" => false,
        "Comment" => crate::menus::enabled(app, "Comment"),
        "AddPage" => app.wb.is_some(),
        VIEW => true,
        _ => match def(id).and_then(|d| d.command) {
            Some(c) => crate::menus::enabled(app, c),
            None => app.wb.is_some(),
        },
    }
}

pub(crate) fn pressed(app: &App, id: &str) -> bool {
    match id {
        "Format" => app.inspector && matches!(app.insp_mode, InspMode::Format | InspMode::Problems),
        "Document" => app.inspector && app.insp_mode == InspMode::Document,
        "TrackChanges" => app.wb.as_ref().is_some_and(|w| w.tracking()),
        _ => false,
    }
}

/// Draw one button cell; returns its response.
#[allow(clippy::too_many_arguments)]
fn cell(ui: &mut egui::Ui, rect: Rect, icon_rect: Rect, salt: (&str, usize), icon: Icon, text: &str, mode: u8, on: bool, enabled: bool, sense: Sense, solo: bool) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(salt), sense);
    // (named, for accessibility and for the Flutter front end: ffi.rs)
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, salt.0));
    let hover = resp.hovered() && enabled;
    let bg = if on { kn_ui::usertheme::color("control-selected-bg", theme::gray(0x5a)) } else if hover { kn_ui::usertheme::color("control-hover-bg", theme::gray(0x48)) } else { Color32::TRANSPARENT };
    let col = if enabled { kn_ui::usertheme::color("icon-color", theme::gray(0xee)) } else { kn_ui::usertheme::color("disabled", theme::gray(0x70)) };
    if mode == 3 {
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(icon_rect.shrink(3.0), icon_rect.height() / 2.0, bg);
        }
        centered(ui.painter(), icon_rect.center(), text, FontId::proportional(13.0), col);
    } else {
        if bg != Color32::TRANSPARENT {
            if solo {
                // a button on its own (Mac): the whole circle, edge to edge, just inside the rim
                capsule::solo_highlight(ui.painter(), icon_rect.center(), bg);
            } else {
                // in a group: a rounded cell inset under its glyph
                ui.painter().rect_filled(icon_rect.shrink(2.0), icon_rect.height() / 2.0, bg);
            }
        }
        let s = 22.0_f32.min(icon_rect.height() - 8.0);
        let ir = Rect::from_center_size(icon_rect.center(), vec2(s, s));
        if !crate::tbicons::draw(ui.painter(), ir, salt.0, col) {
            draw(ui.painter(), ir, icon, col);
        }
        if mode == 1 && kn_ui::theme::toolbar_labels() {
            kn_ui::tblabels::push(rect.center().x, rect.max.y - 7.0, text, if enabled { theme::TEXT_DIM() } else { kn_ui::usertheme::color("disabled", theme::gray(0x70)) });
        }
    }
    resp
}

/// Items with a popover or menu of their own.
fn popup(app: &mut App, id: &str, resp: &egui::Response) {
    let behavior = if id == "Chart" { egui::PopupCloseBehavior::CloseOnClickOutside } else { egui::PopupCloseBehavior::CloseOnClick };
    if has_popup(id) {
        egui::Popup::menu(resp).close_behavior(behavior).show(|ui| popover_body(app, id, ui));
    }
}

/// What an item's popover holds (also shown by the Flutter front end, ffi.rs).
pub fn popover_body(app: &mut App, id: &str, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    match id {
        VIEW => crate::chrome::view_menu(app, ui),
        "Insert" => crate::chrome::insert_menu(app, ui),
        "Table" => crate::chrome::table_popover(app, ui),
        "Chart" => {
            // the suite's chart popover: previews of every type in the document's chart styles
            let (ids, cols) = app.doc().map(kn_ui::chartpicker::styles).unwrap_or_default();
            if let Some(p) = kn_ui::chartpicker::picker(ui, &cols) {
                crate::menus::run(app, &ctx, &format!("Chart > {}", p.name));
                if let (Some(&preset), &[chart]) = (ids.get(p.style), &app.selected_objs()[..]) {
                    if app.doc().and_then(|d| d.chart_preset(chart)) != Some(preset) {
                        app.edit("Chart Style", |d, h| d.apply_chart_preset(h, chart, preset));
                    }
                }
                ui.close();
            }
        }
        "Shape" => crate::chrome::shape_popover(app, ui),
        "Media" => {
            // Pages' Media ▾ (its Apple Intelligence and iPhone camera items aside)
            for (k, label) in ["Choose Photo or Video…", "Content Hub", "Choose Music…", "Add Image Gallery…", "Add Web Video…", "Record Audio", "Choose File…"].iter().enumerate() {
                if k == 6 {
                    ui.separator();
                }
                if ui.button(*label).clicked() {
                    ui.close();
                    crate::media::command(app, label);
                }
            }
        }
        _ => {}
    }
}

/// A toolbar item's own action, by id (the Flutter front end's toolbar).
pub fn press(app: &mut App, ctx: &egui::Context, id: &str) {
    run(app, ctx, id);
}

pub fn has_popup(id: &str) -> bool {
    matches!(id, VIEW | "Insert" | "Table" | "Chart" | "Shape" | "Media")
}

/// A click on an item without a popover.
fn run(app: &mut App, ctx: &egui::Context, id: &str) {
    match id {
        "Text" => crate::insert::insert_object(app, pg_core::objects::NewObject::TextBox),
        "Comment" => crate::menus::run(app, ctx, "Comment"),
        "Format" => app.toggle_inspector(InspMode::Format),
        "Document" => app.toggle_inspector(InspMode::Document),
        "AddPage" => add_page(app),
        _ => {
            if let Some(c) = def(id).and_then(|d| d.command) {
                crate::menus::run(app, ctx, c);
            }
        }
    }
}

/// The toolbar in `bar`.
pub fn toolbar(app: &mut App, ui: &mut egui::Ui, bar: Rect) {
    let ctx = ui.ctx().clone();
    let mode = app.settings.toolbar_mode;
    let customizing = app.tb.customizing;
    // (while an item is dragged: lifted out, and a gap opening where it would land)
    let (list, index) = app.tb.custom.view_ids(&items(app));
    app.tb.custom.begin(bar);
    if let Some(id) = app.tb.custom.dragged_id().map(str::to_string) {
        let w = match id.as_str() {
            SPACE => tbcustom::SPACE_W,
            FLEX => tbcustom::FLEX_MIN_W,
            _ => entry_width(ui, &id, mode, true, customizing) + 2.0 * capsule::PAD + 8.0,
        };
        app.tb.custom.set_gap_w(w);
    }
    // (no click area behind the buttons: it would catch clicks meant for the sidebar,
    // canvas or inspector under the toolbar's empty parts; right-click a button instead)
    let font = FontId::new(15.0, egui::FontFamily::Name("bold".into()));
    let title = app.title();
    // the whole name; a long one gives way first (cut short with "…" down to a minimum), and
    // only then do items go into the » menu
    let title_full = ui.fonts_mut(|f| f.layout_no_wrap(title.clone(), font.clone(), Color32::WHITE).size().x) + 44.0;
    let title_min = title_full.min(140.0);

    // capsules: runs of items between spaces; widths and where the room left goes
    let alone = |i: usize| (i == 0 || is_space(&list[i - 1])) && (i + 1 >= list.len() || is_space(&list[i + 1]));
    let mut widths: Vec<f32> = (0..list.len()).map(|i| entry_width(ui, &list[i], mode, alone(i), customizing)).collect();
    // the title sits after the View item (or first)
    let title_at = if list.first().is_some_and(|f| f == VIEW) { 1 } else { 0 };
    let caps_pad = |shown: &[bool]| -> f32 {
        // 4.5 pt either side of every capsule and 8 between neighbouring capsules
        let mut n = 0;
        let mut in_cap = false;
        for (i, id) in list.iter().enumerate() {
            if !shown[i] {
                continue;
            }
            if is_space(id) {
                in_cap = false;
            } else if !in_cap {
                n += 1;
                in_cap = true;
            }
        }
        n as f32 * (2.0 * capsule::PAD + 8.0)
    };
    let mut shown = vec![true; list.len()];
    let avail = bar.width() - title_min + 8.0;
    let overflow_w = 44.0;
    let total = |shown: &[bool], widths: &[f32]| -> f32 { widths.iter().zip(shown).filter(|(_, s)| **s).map(|(w, _)| *w).sum::<f32>() + caps_pad(shown) };
    let mut overflow: Vec<usize> = Vec::new();
    // items that don't fit go into the » menu, from the end (the last item keeps its place)
    while total(&shown, &widths) + if overflow.is_empty() { 0.0 } else { overflow_w } > avail {
        let Some(i) = (0..list.len().saturating_sub(1)).rev().find(|i| shown[*i] && !is_space(&list[*i])) else { break };
        shown[i] = false;
        overflow.insert(0, i);
    }
    let flexes = list.iter().enumerate().filter(|(i, id)| shown[*i] && *id == FLEX).count();
    let mut spare = (avail - total(&shown, &widths) - if overflow.is_empty() { 0.0 } else { overflow_w }).max(0.0);
    // the title takes what it needs of the room left, the flexible spaces the rest
    let title_w = title_full.min(title_min + spare);
    spare -= title_w - title_min;
    for (i, id) in list.iter().enumerate() {
        if id == FLEX && flexes > 0 {
            widths[i] += spare / flexes as f32;
        }
    }

    // lay out and draw
    let mut x = bar.min.x;
    let cy = if mode == 1 { bar.min.y + 20.0 } else { bar.center().y };
    // (Apple's: capsules 36.5 pt tall; a lone symbol a circle as wide)
    let cap_h = capsule::HEIGHT;
    let mut in_cap: Option<f32> = None;
    let mut caps: Vec<Rect> = Vec::new();
    let painter_idx = ui.painter().add(egui::Shape::Noop);
    // (a capsule holding one symbol alone: its circle, whatever the label under it takes)
    let mut solo_at: Option<Pos2> = None;
    let close_cap = |x: &mut f32, in_cap: &mut Option<f32>, caps: &mut Vec<Rect>, solo_at: &mut Option<Pos2>| {
        if let Some(x0) = in_cap.take() {
            *x += capsule::PAD;
            caps.push(match solo_at.take() {
                Some(at) => capsule::solo_rect(at),
                None => Rect::from_min_max(pos2(x0, cy - cap_h / 2.0), pos2(*x, cy + cap_h / 2.0)),
            });
            *x += 8.0;
        }
    };
    let mut clicked: Option<String> = None;
    let mut grabbed: Option<(egui::Response, usize)> = None;
    let ctrl = ui.input(|i| i.modifiers.command);
    for i in 0..=list.len() {
        if i == title_at {
            close_cap(&mut x, &mut in_cap, &mut caps, &mut solo_at);
            let tr = Rect::from_min_size(pos2(x + 8.0, bar.min.y), vec2(title_w - 16.0, bar.height()));
            let mut name = title.clone();
            let fits = |s: &str, ui: &egui::Ui| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x) <= tr.width() - 28.0;
            while !fits(&name, ui) && name.chars().count() > 2 {
                let n = name.chars().count();
                name = name.chars().take(n.saturating_sub(2)).collect::<String>() + "…";
                name = name.replacen("……", "…", 1);
            }
            let dirty = app.doc().is_some_and(|d| d.dirty);
            if !customizing {
                crate::chrome::title_item(app, ui, tr, cy, &name, font.clone(), dirty);
            } else {
                ui.painter().text(pos2(tr.min.x, cy), Align2::LEFT_CENTER, &name, font.clone(), theme::TEXT_DIM());
            }
            x += title_w;
        }
        let Some(id) = list.get(i) else { break };
        if !shown[i] {
            continue;
        }
        if is_space(id) {
            close_cap(&mut x, &mut in_cap, &mut caps, &mut solo_at);
            let r = Rect::from_min_size(pos2(x - 8.0, bar.min.y), vec2(widths[i] + 8.0, bar.height()));
            // while customizing spaces show as outlines, dragged like any item
            if let (true, Some(k)) = (customizing, index[i]) {
                let look = if id == FLEX { Look::Flex } else { Look::Space };
                app.tb.custom.space(ui, Rect::from_center_size(pos2(r.center().x, cy), vec2(r.width() - 2.0, 30.0)), k, id, look);
            }
            x += widths[i];
            continue;
        }
        if in_cap.is_none() {
            in_cap = Some(x);
            x += capsule::PAD;
        }
        let w = widths[i];
        let r = Rect::from_min_max(pos2(x, bar.min.y), pos2(x + w, bar.max.y));
        let icon_r = Rect::from_center_size(pos2(r.center().x, cy), vec2(w, cap_h - 4.0));
        // (one symbol on its own: a circle)
        let solo = alone(i) && mode != 3 && id != ZOOM;
        if solo {
            solo_at = Some(icon_r.center());
        }
        if let Some(k) = index[i] {
            app.tb.custom.place(k, r);
        }
        x += w;
        let Some(dd) = def(id) else { continue };
        let on = enabled(app, id);
        let sense = if customizing || ctrl { Sense::click_and_drag() } else if on { Sense::click() } else { Sense::hover() };
        if id == ZOOM {
            let resp = ui.interact(r, ui.scope_id().with(("tb", i)), sense);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ZOOM));
            let zr = Rect::from_center_size(pos2(r.center().x, cy), vec2(76.0, cap_h - 4.0));
            if resp.hovered() {
                ui.painter().rect_filled(zr.shrink(2.0), 16.0, kn_ui::usertheme::color("control-hover-bg", theme::gray(0x48)));
            }
            // "100% ⌄" in bold, the chevron right after the number, centred together (Mac N2)
            let f = FontId::new(14.5, egui::FontFamily::Name("bold".into()));
            let g = ui.painter().layout_no_wrap(format!("{:.0}%", app.canvas.zoom * 100.0), f, theme::TEXT());
            let total = g.size().x + 4.0 + 10.0;
            let x0 = zr.center().x - total / 2.0;
            ui.painter().galley(pos2(x0, cy - g.size().y / 2.0), g, theme::TEXT());
            draw(ui.painter(), Rect::from_center_size(pos2(x0 + total - 5.0, cy + 1.0), vec2(10.0, 10.0)), Icon::ChevronDown, theme::TEXT());
            if mode == 1 {
                kn_ui::tblabels::push(r.center().x, r.max.y - 7.0, "Zoom", theme::TEXT_DIM());
            }
            if resp.drag_started() {
                grabbed = Some((resp.clone(), i));
            } else if !customizing {
                egui::Popup::menu(&resp).show(|ui| crate::chrome::zoom_menu(app, ui));
                egui::Popup::context_menu(&resp).id(resp.id.with("tb-context")).show(|ui| toolbar_menu(app, ui));
                resp.on_hover_text(dd.tip);
            }
        } else {
            let resp = cell(ui, r, icon_r, (id.as_str(), i), dd.icon, dd.label, mode, pressed(app, id), on, sense, solo);
            if resp.drag_started() {
                grabbed = Some((resp.clone(), i));
            } else if !customizing {
                if has_popup(id) {
                    popup(app, id, &resp);
                } else if resp.clicked() {
                    clicked = Some(id.clone());
                }
                egui::Popup::context_menu(&resp).id(resp.id.with("tb-context")).show(|ui| toolbar_menu(app, ui));
                resp.on_hover_text(dd.tip);
            }
        }
        if list.get(i + 1).is_none_or(|n| is_space(n)) {
            close_cap(&mut x, &mut in_cap, &mut caps, &mut solo_at);
        }
    }
    close_cap(&mut x, &mut in_cap, &mut caps, &mut solo_at);
    // » : the items that didn't fit
    if !overflow.is_empty() {
        let r = Rect::from_center_size(pos2(bar.max.x - overflow_w / 2.0, cy), vec2(40.0, cap_h - 4.0));
        let resp = ui.interact(r, ui.scope_id().with("tb-overflow"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More"));
        // (a circle of its own, as any lone button)
        caps.push(capsule::solo_rect(r.center()));
        if resp.hovered() {
            capsule::solo_highlight(ui.painter(), r.center(), kn_ui::usertheme::color("control-hover-bg", theme::gray(0x48)));
        }
        draw(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), Icon::Overflow, theme::TEXT());
        egui::Popup::menu(&resp).show(|ui| {
            for &i in &overflow {
                let id = list[i].clone();
                let on = enabled(app, &id) && !has_popup(&id);
                if ui.add_enabled(on, egui::Button::new(def(&id).map(|d| d.label).unwrap_or(""))).clicked() {
                    clicked = Some(id);
                }
            }
        });
    }
    crate::chrome::paint_capsules(ui, painter_idx, &caps);
    // (Icon and Text: the titles under the icons, the cells kept at their Icon Only widths)
    kn_ui::tblabels::paint(ui.painter(), label_font());
    if let Some((resp, i)) = grabbed {
        if let Some(k) = index[i] {
            app.tb.custom.grab(&resp, k, &list[i]);
        }
    }
    if let Some(id) = clicked {
        run(app, &ctx, &id);
    }
}

/// Letters's items for the suite's Customize Toolbar (kn_ui::tbcustom): how each looks in the
/// sheet, and the symbols.
fn entries() -> Vec<Entry> {
    ITEMS
        .iter()
        .map(|d| {
            let look = match d.id {
                SPACE => Look::Space,
                FLEX => Look::Flex,
                ZOOM => Look::Wide(76.0),
                _ => Look::Circle,
            };
            Entry::new(d.id, d.label, d.tip, look)
        })
        .collect()
}

/// Runs `f` with Letters's Spec (the zoom and the document's name as they are now).
fn with_spec<R>(app: &App, f: impl FnOnce(&Spec) -> R) -> R {
    let zoom = format!("{:.0}%", app.canvas.zoom * 100.0);
    let glyph = move |p: &egui::Painter, id: &str, _slot: usize, r: Rect, col: Color32| {
        if id == ZOOM {
            p.text(pos2(r.min.x + 14.0, r.center().y), Align2::LEFT_CENTER, &zoom, FontId::proportional(14.0), col);
            draw(p, Rect::from_center_size(pos2(r.max.x - 14.0, r.center().y), vec2(10.0, 10.0)), Icon::ChevronDown, col);
        } else if !crate::tbicons::draw(p, r, id, col) {
            if let Some(d) = def(id) {
                draw(p, r, d.icon, col);
            }
        }
    };
    let spec = Spec {
        items: entries(),
        defaults: DEFAULT.iter().map(|s| s.to_string()).collect(),
        title: Some(app.title()),
        title_after: 1,
        accent: theme::ACCENT(),
        on_accent: kn_ui::usertheme::color("selection-text", Color32::WHITE),
        glyph: &glyph,
        extra: Vec::new(),
    };
    f(&spec)
}

/// While something is dragged: its image under the pointer, the toolbar opening a gap where it
/// would land, and what happens when it is let go; the puff of a removed item (kn_ui::tbcustom).
pub fn drag_overlay(app: &mut App, ctx: &egui::Context) {
    let list = items(app);
    let mut custom = std::mem::take(&mut app.tb.custom);
    let new = with_spec(app, |spec| custom.overlay(ctx, spec, &list));
    app.tb.custom = custom;
    if let Some(new) = new {
        set_items(app, &new);
    }
}

/// View > Customize Toolbar…: the suite's sheet that drops down from the toolbar.
pub fn sheet(app: &mut App, ctx: &egui::Context) {
    let list = items(app);
    let mut open = app.tb.customizing;
    let mut mode = app.settings.toolbar_mode;
    let mut custom = std::mem::take(&mut app.tb.custom);
    with_spec(app, |spec| custom.sheet(ctx, spec, &list, &mut open, Some(&mut mode)));
    app.tb.custom = custom;
    app.tb.customizing = open;
    if mode != app.settings.toolbar_mode {
        app.settings.toolbar_mode = mode;
        app.settings.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_have_unique_ids_and_defaults_exist() {
        let mut ids: Vec<&str> = ITEMS.iter().map(|d| d.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert!(DEFAULT.iter().all(|id| def(id).is_some()));
        // every command an item runs is a menu command
        let bad: Vec<&str> = ITEMS.iter().filter_map(|d| d.command).filter(|c| !crate::menus::is_command(c)).collect();
        assert!(bad.is_empty(), "{bad:?}");
    }
}

/// The toolbar's Add Page: a page break at the end of a word-processing document (a new blank
/// page, the caret on it), a new page after the current one in page layout.
pub fn add_page(app: &mut App) {
    let wp = app.wb.as_ref().is_some_and(|w| w.is_word_processing());
    if wp {
        let Some(st) = app.wb.as_ref().and_then(|w| w.body_storage()) else { return };
        let n = app.doc().map(|d| d.storage_text(st).len()).unwrap_or(0);
        app.cursor = Some(crate::app::Cursor { storage: st, owner: crate::app::Owner::Body, anchor: n, caret: n, goal_x: None });
        crate::text::replace_selection(app, "\u{5}", "Add Page", false);
        app.canvas.follow_caret = true;
    } else {
        let at = app.current_page();
        app.edit_pages("Add Page", |p, h| p.add_layout_page(h, at));
        app.refresh();
        app.canvas.reveal_page(at + 1);
    }
}

/// A toolbar button's context menu: display mode and Customize Toolbar…
fn toolbar_menu(app: &mut App, ui: &mut egui::Ui) {
    for (m, name) in [(1u8, "Icon and Text"), (2, "Icon Only"), (3, "Text Only")] {
        if ui.radio(app.settings.toolbar_mode == m, name).clicked() {
            app.settings.toolbar_mode = m;
            app.settings.save();
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Customize Toolbar…").clicked() {
        app.tb.customizing = true;
        ui.close();
    }
}
