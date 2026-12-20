//! The Text inspector for table cells, one for the suite (Numbers 15.4's, as Values drew it
//! first): Style (font, typeface and size, B I U S and the ⚙ options, text colour, alignment,
//! vertical alignment, wrap, indent, spacing) and Layout (text inset, indents). Keydeck, Values
//! and Letters draw this same panel and apply what it returns to their selected cells.
use egui::{Color32, RichText};
use kn_model::format::TextProp;
use kn_model::tablecells::CellAlign;
use kn_model::{Align, CharStyle, Color, TableCellStyle, VAlign};

use crate::icons::Icon;
use crate::theme;

/// What the panel changed this frame.
#[derive(Default)]
pub struct Changes {
    /// Character and paragraph changes, each with its undo name.
    pub props: Vec<(&'static str, TextProp)>,
    pub align: Option<CellAlign>,
    pub valign: Option<VAlign>,
    pub wrap: Option<bool>,
    /// Text Inset (all sides).
    pub pad: Option<[f32; 4]>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.props.is_empty() && self.align.is_none() && self.valign.is_none() && self.wrap.is_none() && self.pad.is_none()
    }
    /// The undo name for the whole change.
    pub fn name(&self) -> Option<&'static str> {
        self.props.first().map(|p| p.0).or(self.align.map(|_| "Alignment")).or(self.valign.map(|_| "Alignment")).or(self.wrap.map(|_| "Wrap Text")).or(self.pad.map(|_| "Text Inset"))
    }
}

/// The panel for cells styled `st`, their text looking like `run` (a rich cell's first run, or
/// the selected words'), in font family `family`. `fonts`: the font families to offer;
/// `ps_name`: a family's PostScript name for the Font property.
pub fn panel(ui: &mut egui::Ui, st: &TableCellStyle, run: &CharStyle, family: &str, fonts: &[String], ps_name: impl Fn(&str) -> String) -> Changes {
    let mut out = Changes::default();
    let para = st.para.clone();
    // Style | Layout (Numbers' Text inspector)
    let key = ui.scope_id().with("cell-text-subtab");
    let mut sub = ui.data(|m| m.get_temp::<usize>(key)).unwrap_or(0);
    ui.add_space(4.0);
    seg_small(ui, &["Style", "Layout"], &mut sub);
    ui.data_mut(|m| m.insert_temp(key, sub));
    let pt_row = |ui: &mut egui::Ui, label: &str, v: f32, range: std::ops::RangeInclusive<f64>| -> Option<f32> {
        let mut r = None;
        ui.horizontal(|ui| {
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut x = f64::from(v);
                if theme::stepper(ui, &mut x, 1.0, range, " pt", 0) {
                    r = Some(x.round() as f32);
                }
            });
        });
        r
    };
    if sub == 1 {
        section(ui, "Text Inset");
        if let Some(v) = pt_row(ui, "All Sides", st.padding[0], 0.0..=200.0) {
            out.pad = Some([v; 4]);
        }
        section(ui, "Indents");
        // First, Left, Right: three fields in one row, each named underneath (the Mac's)
        let (mut a, mut b, mut c) = (para.first_line_indent as f64, para.left_indent as f64, para.right_indent as f64);
        let ch = theme::captioned_steppers(ui, None, &mut [("First", &mut a, -500.0..=500.0), ("Left", &mut b, 0.0..=500.0), ("Right", &mut c, 0.0..=500.0)], " pt");
        if ch[0] {
            out.props.push(("First Line Indent", TextProp::FirstIndent(a as f32)));
        }
        if ch[1] {
            out.props.push(("Left Indent", TextProp::LeftIndent(b as f32)));
        }
        if ch[2] {
            out.props.push(("Right Indent", TextProp::RightIndent(c as f32)));
        }
        return out;
    }
    section(ui, "Font");
    if let Some(f) = theme::font_combo(ui, "cell-font", family, fonts, ui.available_width()) {
        out.props.push(("Font", TextProp::Font(ps_name(&f))));
    }
    ui.horizontal(|ui| {
        let typeface = match (run.bold, run.italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            (false, true) => "Italic",
            _ => "Regular",
        };
        theme::combo("cell-typeface").selected_text(typeface).width(theme::left_of_stepper(ui)).show_ui(ui, |ui| {
            for (n, bo, it) in [("Regular", false, false), ("Italic", false, true), ("Bold", true, false), ("Bold Italic", true, true)] {
                if ui.selectable_label(n == typeface, n).clicked() && n != typeface {
                    if bo != run.bold {
                        out.props.push(("Bold", TextProp::Bold(bo)));
                    }
                    if it != run.italic {
                        out.props.push(("Italic", TextProp::Italic(it)));
                    }
                }
            }
        });
        let mut size = run.size as f64;
        if theme::stepper(ui, &mut size, 1.0, 1.0..=1000.0, " pt", 0) {
            out.props.push(("Font Size", TextProp::Size(size.round() as f32)));
        }
    });
    // B I U S, then the ⚙ advanced options (Numbers' Font row)
    ui.horizontal(|ui| {
        let w = ui.available_width();
        ui.allocate_ui(egui::vec2(w - theme::STEPPER_W - ui.spacing().item_spacing.x, theme::CONTROL_H), |ui| {
            if let Some(c) = bius(ui, "cell-bius", run) {
                out.props.push(c);
            }
        });
        font_gear(ui, run, &mut out.props);
    });
    ui.horizontal(|ui| {
        ui.label("Text Color");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut v = c32(run.color);
            let id = ui.next_auto_id();
            if crate::colors::color_well(ui, id, &mut v, 64.0) {
                out.props.push(("Text Color", TextProp::Color(from_c32(v))));
            }
        });
    });

    section(ui, "Alignment");
    // left, centre, right, justify, Auto-Align (Numbers' icon row)
    let hcur = match st.align {
        Align::Left => 0,
        Align::Center => 1,
        Align::Right => 2,
        Align::Justify => 3,
        Align::Natural => 4,
    };
    let tips = ["Align Left", "Center", "Align Right", "Justify", "Auto-Align Text"];
    let before = ui.cursor().min;
    if let Some(i) = icon_segments(ui, "cell-align", 5, Some(hcur), align_icon) {
        if i != hcur {
            out.align = Some([CellAlign::Left, CellAlign::Center, CellAlign::Right, CellAlign::Justify, CellAlign::Auto][i]);
        }
    }
    let row = egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), theme::CONTROL_H));
    if let Some(p) = ui.ctx().pointer_hover_pos().filter(|p| row.contains(*p)) {
        let k = (((p.x - row.min.x) / (row.width() / 5.0)) as usize).min(4);
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("cell-align-tip"), egui::PopupAnchor::Pointer).gap(12.0).show(|ui| {
            ui.label(tips[k]);
        });
    }
    ui.add_space(6.0);
    let vcur = match st.valign {
        VAlign::Top => 0,
        VAlign::Middle => 1,
        VAlign::Bottom => 2,
    };
    if let Some(i) = icon_segments(ui, "cell-valign", 3, Some(vcur), valign_icon) {
        if i != vcur {
            out.valign = Some([VAlign::Top, VAlign::Middle, VAlign::Bottom][i]);
        }
    }
    ui.add_space(6.0);
    let mut w = st.wrap;
    if theme::checkbox(ui, &mut w, "Wrap text in cell").changed() {
        out.wrap = Some(w);
    }
    // indent: decrease / increase (a tab stop's worth each)
    ui.add_space(6.0);
    if let Some(i) = icon_segments(ui, "cell-indent", 2, None, indent_icon) {
        let v = if i == 0 { (para.left_indent - 36.0).max(0.0) } else { para.left_indent + 36.0 };
        out.props.push((if i == 0 { "Decrease Indent" } else { "Increase Indent" }, TextProp::LeftIndent(v)));
    }
    // Spacing: line spacing (lines), before and after paragraphs
    if theme::disclosure(ui, "cell-spacing", "Spacing", None) {
        let amount = match para.line_spacing {
            kn_model::LineSpacing::Relative(a) => a,
            _ => 1.0,
        };
        ui.horizontal(|ui| {
            ui.label("Lines");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut v = f64::from(amount);
                if theme::stepper(ui, &mut v, 0.1, 0.5..=10.0, "", 1) {
                    out.props.push(("Line Spacing", TextProp::LineSpacing(v as f32)));
                }
            });
        });
        if let Some(v) = pt_row(ui, "Before Paragraph", para.space_before, 0.0..=500.0) {
            out.props.push(("Space Before", TextProp::SpaceBefore(v)));
        }
        if let Some(v) = pt_row(ui, "After Paragraph", para.space_after, 0.0..=500.0) {
            out.props.push(("Space After", TextProp::SpaceAfter(v)));
        }
    }
    out
}

fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied((c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8, (c.a * 255.0).round() as u8)
}

fn from_c32(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.separator();
    ui.label(theme::bold(title).size(14.0));
    ui.add_space(2.0);
}

/// Keynote's inner switch (Style | Layout): rounded rectangles, the selected one in the accent.
pub fn seg_small(ui: &mut egui::Ui, labels: &[&str], cur: &mut usize) {
    let radius = 7.0;
    if *cur >= labels.len() {
        *cur = 0;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::CONTROL_H), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, radius, crate::usertheme::color("control-bg", theme::gray(0x33)));
    let w = rect.width() / labels.len() as f32;
    for (i, l) in labels.iter().enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(rect.min.x + w * i as f32, rect.min.y), egui::vec2(w, rect.height()));
        let resp = ui.interact(r, ui.scope_id().with(("seg", labels.join("|"), i)), egui::Sense::click());
        let sel = *cur == i;
        if sel {
            p.rect_filled(r, radius, theme::ACCENT());
        } else if resp.hovered() {
            p.rect_filled(r, radius, crate::usertheme::color("control-hover-bg", theme::gray(0x40)));
        }
        if i > 0 && !sel && *cur != i - 1 {
            p.line_segment([egui::pos2(r.min.x, r.min.y + 8.0), egui::pos2(r.min.x, r.max.y - 8.0)], egui::Stroke::new(1.0, crate::usertheme::color("separator", theme::gray(0x55))));
        }
        theme::centered(&p, r.center(), *l, egui::FontId::proportional(14.0), if sel { crate::usertheme::color("selection-text", Color32::WHITE) } else { theme::TEXT() });
        if resp.clicked() {
            *cur = i;
        }
    }
    ui.add_space(2.0);
}

/// A row of icon segments (one may be selected): the clicked one.
pub fn icon_segments(ui: &mut egui::Ui, id: &str, n: usize, selected: Option<usize>, draw: impl Fn(&egui::Painter, egui::Rect, usize, Color32)) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::CONTROL_H), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 7.0, theme::CONTROL_BG());
    p.rect_stroke(rect, 7.0, egui::Stroke::new(1.0, theme::SEPARATOR()), egui::StrokeKind::Inside);
    let w = rect.width() / n as f32;
    let mut clicked = None;
    for i in 0..n {
        let r = egui::Rect::from_min_size(egui::pos2(rect.min.x + w * i as f32, rect.min.y), egui::vec2(w, rect.height()));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), egui::Sense::click());
        let sel = selected == Some(i);
        if sel {
            p.rect_filled(r, 7.0, theme::ACCENT());
        } else if resp.hovered() {
            p.rect_filled(r, 7.0, theme::SEPARATOR());
        }
        if i > 0 && !sel && selected != Some(i - 1) {
            p.line_segment([egui::pos2(r.min.x, r.min.y + 8.0), egui::pos2(r.min.x, r.max.y - 8.0)], egui::Stroke::new(1.0, theme::SEPARATOR()));
        }
        draw(&p, r, i, if sel { crate::usertheme::color("selection-text", Color32::WHITE) } else { theme::TEXT() });
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// The B I U S row (several can be on): the clicked one as a property change.
pub fn bius(ui: &mut egui::Ui, id: &str, run: &CharStyle) -> Option<(&'static str, TextProp)> {
    let states = [run.bold, run.italic, run.underline, run.strike];
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::CONTROL_H), egui::Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 7.0, theme::CONTROL_BG());
    p.rect_stroke(rect, 7.0, egui::Stroke::new(1.0, theme::SEPARATOR()), egui::StrokeKind::Inside);
    let cw = rect.width() / 4.0;
    let mut out = None;
    for (i, (icon, on)) in [Icon::Bold, Icon::Italic, Icon::Underline, Icon::Strike].into_iter().zip(states).enumerate() {
        let r = egui::Rect::from_min_size(egui::pos2(rect.min.x + cw * i as f32, rect.min.y), egui::vec2(cw, rect.height()));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), egui::Sense::click());
        // on cells join into one run, a thin white line between neighbours
        theme::seg_cell(&p, r, 7.0, on, i > 0 && states[i - 1], i < 3 && states[i + 1], resp.hovered(), theme::SEPARATOR());
        if i > 0 && !on && !states[i - 1] {
            p.line_segment([egui::pos2(r.min.x, r.min.y + 8.0), egui::pos2(r.min.x, r.max.y - 8.0)], egui::Stroke::new(1.0, theme::SEPARATOR()));
        }
        let col = if on { crate::usertheme::color("selection-text", Color32::WHITE) } else { theme::TEXT() };
        crate::icons::panel(&p, r, icon, col);
        if resp.clicked() {
            out = Some(match i {
                0 => ("Bold", TextProp::Bold(!on)),
                1 => ("Italic", TextProp::Italic(!on)),
                2 => ("Underline", TextProp::Underline(!on)),
                _ => ("Strikethrough", TextProp::Strike(!on)),
            });
        }
    }
    out
}

/// The advanced font options' button: the font gear and a chevron, the pair centred in it.
fn gear_button(ui: &mut egui::Ui, width: f32) -> egui::Response {
    let resp = ui.add_sized([width, theme::CONTROL_H], egui::Button::new(""));
    let col = if resp.enabled() { theme::TEXT() } else { ui.visuals().disable(theme::TEXT()) };
    let c = resp.rect.center();
    let cell = |x: f32| egui::Rect::from_center_size(egui::pos2(x, c.y), egui::vec2(crate::icons::PANEL, resp.rect.height()));
    let left = c.x - (crate::icons::PANEL + 2.0 + 12.0) / 2.0;
    crate::icons::panel(ui.painter(), cell(left + crate::icons::PANEL / 2.0), Icon::FontGear, col);
    crate::icons::draw(ui.painter(), egui::Rect::from_center_size(egui::pos2(left + crate::icons::PANEL + 2.0 + 6.0, c.y), egui::vec2(12.0, 12.0)), Icon::ChevronDown, col);
    resp
}

/// The ⚙ advanced font options (Character Spacing, Baseline, Capitalization).
pub fn font_gear(ui: &mut egui::Ui, run: &CharStyle, changes: &mut Vec<(&'static str, TextProp)>) {
    let gear = gear_button(ui, theme::STEPPER_W);
    egui::Popup::menu(&gear).show(|ui| {
        ui.set_min_width(220.0);
        let mut tracking = run.tracking * 100.0;
        ui.horizontal(|ui| {
            ui.label("Character Spacing");
            if theme::stepper32(ui, &mut tracking, 1.0, -50.0..=200.0, " %", 0) {
                changes.push(("Character Spacing", TextProp::Tracking(tracking.round() / 100.0)));
            }
        });
        ui.separator();
        ui.label(RichText::new("Baseline").color(theme::TEXT_DIM()));
        for (v, n) in [(0i8, "Default"), (1, "Superscript"), (-1, "Subscript")] {
            if ui.selectable_label(run.script == v, n).clicked() {
                changes.push(("Baseline", TextProp::Script(v)));
            }
        }
        ui.separator();
        ui.label(RichText::new("Capitalization").color(theme::TEXT_DIM()));
        for (c, n) in [(kn_model::Caps::None, "None"), (kn_model::Caps::All, "All Caps"), (kn_model::Caps::Small, "Small Caps"), (kn_model::Caps::Title, "Title Case"), (kn_model::Caps::Start, "Start Case")] {
            if ui.selectable_label(run.caps == c, n).clicked() {
                changes.push(("Capitalization", TextProp::Caps(c)));
            }
        }
    });
}

/// Horizontal alignment icons: left, centre, right, justify, Auto-Align.
pub fn align_icon(pt: &egui::Painter, r: egui::Rect, i: usize, col: Color32) {
    let icon = [Icon::AlignLeft, Icon::AlignCenter, Icon::AlignRight, Icon::AlignJustify, Icon::AlignAuto][i.min(4)];
    crate::icons::panel(pt, r, icon, col);
}

/// Indent segment icons: decrease (0), increase (1).
pub fn indent_icon(pt: &egui::Painter, r: egui::Rect, i: usize, col: Color32) {
    crate::icons::panel(pt, r, if i == 0 { Icon::Outdent } else { Icon::Indent }, col);
}

/// Vertical alignment icons: top, middle, bottom.
pub fn valign_icon(pt: &egui::Painter, r: egui::Rect, i: usize, col: Color32) {
    crate::icons::panel(pt, r, [Icon::VTop, Icon::VMiddle, Icon::VBottom][i.min(2)], col);
}
