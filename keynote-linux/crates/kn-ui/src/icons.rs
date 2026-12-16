//! Toolbar / inspector icons drawn as vector strokes, after Keynote 15.4's toolbar symbols
//! (sidebar, play, add slide, table, chart, text, shape, media, comment, share, format,
//! animate, document). Each icon is drawn into a square `r` in the given colour.
//!
//! The toolbar's icons (and the same buttons' icons in menus and Customize Toolbar) come from
//! the suite's icon font, Bramble Icons (data/icons: Phosphor and Tabler, MIT, plus Bramble
//! Office's own set), one icon per button in every app; the strokes below draw the rest, and
//! stand in for those until the font is loaded.

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Keydeck's mark (the app menu): a wall screen on its roller showing a pie and bars.
    Projector,
    /// Three lines: all the menus (the touch apps' menu button).
    Menu,
    Undo,
    Redo,
    Sidebar,
    Play,
    AddSlide,
    Table,
    Chart,
    Text,
    Shape,
    Media,
    Comment,
    Share,
    Format,
    Animate,
    Document,
    ChevronDown,
    // menu icons (Keynote 15.4's menus show these SF Symbols)
    Print,
    Search,
    Line,
    Highlight,
    Gallery,
    WebVideo,
    LiveVideo,
    Audio,
    File,
    LayerForward,
    LayerFront,
    LayerBackward,
    LayerBack,
    AlignObjects,
    Distribute,
    FlipH,
    FlipV,
    List,
    Palette,
    Sliders,
    Music,
    Photo,
    Mic,
    Smiley,
    // toolbar items (View > Customize Toolbar…)
    PlayWindow,
    Rehearse,
    Layouts,
    Skip,
    Record,
    Group,
    Ungroup,
    Bigger,
    Smaller,
    Superscript,
    Subscript,
    Outdent,
    Indent,
    Connect,
    CopyStyle,
    PasteStyle,
    Guides,
    Mask,
    RemoveBg,
    Lock,
    Unlock,
    Fonts,
    Link,
    Overflow,
    // buttons that had borrowed another's icon (Insert and Add Page drew Add Slide's, …)
    Insert,
    /// Letters' Insert (text with a plus; Values' Insert is the frame with dots)
    InsertText,
    // the Format panels' icons (one per role in all three apps; drawn with `panel`)
    Bold,
    Italic,
    Underline,
    Strike,
    FontGear,
    Plus,
    Minus,
    Check,
    Close,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    AlignAuto,
    VTop,
    VMiddle,
    VBottom,
    ListStyle,
    FileMissing,
    Replace,
    AutoCrop,
    CaretLeft,
    CaretRight,
    BorderAll,
    BorderInside,
    BorderOutside,
    BorderLeft,
    BorderCenter,
    BorderRight,
    BorderTop,
    BorderMiddle,
    BorderBottom,
    Reverse,
    RotateCw,
    RotateCcw,
    ArrowRight,
    ArrowLeft,
    ArrowDown,
    ArrowUp,
    ArrowDownRight,
    ArrowDownLeft,
    ArrowUpRight,
    ArrowUpLeft,
    Eyedropper,
    /// the Colors window's Color Sliders mode (red, green and blue sliders)
    ColorSliders,
    /// the Colors window's Color Palettes mode (four coloured squares)
    ColorPalettes,
    AddPage,
    Category,
    Pivot,
    Organize,
    TrackChanges,
    WordCount,
    ObjectList,
}

/// The egui font family of Bramble Icons (theme::install_fonts loads it).
pub const FAMILY: &str = "bramble-icons";

/// How far (in the 24-unit grid) to move an icon from its box's centre so it looks centred:
/// Format's turned brush carries its weight low and left (measured at 2×: 1.7 px below,
/// 2 px left of its box's centre at 24 pt); Letters' Insert carries it low too.
fn optical(icon: Icon) -> egui::Vec2 {
    match icon {
        Icon::Format => vec2(0.5, -0.85),
        // Letters' Insert: the plus sits above the lines, so the lines (the weight) read low
        Icon::InsertText => vec2(0.0, -1.1), // (raised; 1.5 was a touch high to the user)
        _ => egui::Vec2::ZERO,
    }
}

/// Whether the icon font is loaded (until it is, the drawn icons stand in).
pub fn font_loaded(ctx: &egui::Context) -> bool {
    ctx.fonts(|f| f.definitions().families.contains_key(&egui::FontFamily::Name(FAMILY.into())))
}

/// The suite's chosen icon for a button, as its Bramble Icons character.
pub fn glyph(icon: Icon) -> Option<char> {
    Some(match icon {
        Icon::Sidebar => '\u{F04B7}', // ph.SIDEBAR_SIMPLE
        Icon::Insert => '\u{F1F0B}', // bo.INSERT
        Icon::InsertText => '\u{F1F0A}', // bo.INSERT_TEXT
        Icon::AddSlide => '\u{F1F00}', // bo.ADD_SLIDE
        Icon::AddPage => '\u{F024D}', // ph.FILE_PLUS
        Icon::Play => '\u{F0A25}', // ph_fill.PLAY
        Icon::Menu => '\u{F035A}', // ph.LIST
        Icon::Undo => '\u{F0071}', // ph.ARROW_U_UP_LEFT
        Icon::Redo => '\u{F0072}', // ph.ARROW_U_UP_RIGHT
        Icon::Category => '\u{F0354}', // ph.LIST_DASHES
        Icon::Pivot => '\u{F1F0F}', // bo.PIVOT
        Icon::Table => '\u{F052E}', // ph.TABLE
        Icon::Chart => '\u{F0149}', // ph.CHART_PIE_SLICE
        Icon::Text => '\u{F1F19}', // bo.TEXT_BOX
        Icon::Shape => '\u{F1F16}', // bo.SHAPES
        Icon::Media => '\u{F03F5}', // ph.PAPERCLIP
        Icon::Comment => '\u{F015B}', // ph.CHAT_TEXT
        Icon::Share => '\u{F0220}', // ph.EXPORT
        Icon::Format => '\u{F1F07}', // bo.FORMAT_BRUSH
        Icon::Organize => '\u{F0298}', // ph.FUNNEL_SIMPLE
        Icon::Animate => '\u{F1F01}', // bo.ANIMATE
        Icon::Document => '\u{F0254}', // ph.FILE_TEXT
        Icon::TrackChanges => '\u{F1F1B}', // bo.TRACK_CHANGES
        Icon::LayerForward => '\u{F1CF6}', // tb.STACK_FORWARD
        Icon::LayerBackward => '\u{F1CF5}', // tb.STACK_BACKWARD
        Icon::LayerFront => '\u{F1CF7}', // tb.STACK_FRONT
        Icon::LayerBack => '\u{F1CF4}', // tb.STACK_BACK
        Icon::FlipH => '\u{F1F05}', // bo.FLIP_HORIZONTAL
        Icon::FlipV => '\u{F1F06}', // bo.FLIP_VERTICAL
        Icon::Group => '\u{F1F08}', // bo.GROUP
        Icon::Ungroup => '\u{F1F1C}', // bo.UNGROUP
        Icon::Bigger => '\u{F1F18}', // bo.TEXT_BIGGER
        Icon::Smaller => '\u{F1F1A}', // bo.TEXT_SMALLER
        Icon::Superscript => '\u{F0552}', // ph.TEXT_SUPERSCRIPT
        Icon::Subscript => '\u{F0551}', // ph.TEXT_SUBSCRIPT
        Icon::CopyStyle => '\u{F1F04}', // bo.COPY_STYLE
        Icon::PasteStyle => '\u{F1F0E}', // bo.PASTE_STYLE
        Icon::Guides => '\u{F0483}', // ph.RULER
        Icon::Mask => '\u{F01B8}', // ph.CROP
        Icon::RemoveBg => '\u{F1F14}', // bo.REMOVE_BACKGROUND_3
        Icon::Lock => '\u{F0361}', // ph.LOCK_SIMPLE
        Icon::Unlock => '\u{F0360}', // ph.LOCK_SIMPLE_OPEN
        Icon::Fonts => '\u{F053F}', // ph.TEXT_AA
        Icon::Link => '\u{F034E}', // ph.LINK
        Icon::Sliders => '\u{F0BED}', // tb.ADJUSTMENTS_HORIZONTAL
        Icon::Search => '\u{F036A}', // ph.MAGNIFYING_GLASS
        Icon::Print => '\u{F0452}', // ph.PRINTER
        Icon::WordCount => '\u{F0357}', // ph.LIST_NUMBERS
        Icon::PlayWindow => '\u{F1F10}', // bo.PLAY_WINDOW
        Icon::Rehearse => '\u{F1F12}', // bo.REHEARSE
        Icon::ObjectList => '\u{F0352}', // ph.LIST_BULLETS
        Icon::Layouts => '\u{F1F0C}', // bo.LAYOUTS
        Icon::Skip => '\u{F1F17}', // bo.SKIP_SLIDE
        Icon::Record => '\u{F1F11}', // bo.RECORD
        Icon::Outdent => '\u{F1F0D}', // bo.OUTDENT
        Icon::Indent => '\u{F1F09}', // bo.INDENT
        Icon::Connect => '\u{F1F03}', // bo.CONNECTION
        Icon::FontGear => '\u{F02A1}', // ph.GEAR_FINE
        Icon::Plus => '\u{F0447}', // ph.PLUS
        Icon::Minus => '\u{F0392}', // ph.MINUS
        Icon::Check => '\u{F0164}', // ph.CHECK
        Icon::Close => '\u{F05E4}', // ph.X
        Icon::AlignLeft => '\u{F0542}', // ph.TEXT_ALIGN_LEFT
        Icon::AlignCenter => '\u{F0540}', // ph.TEXT_ALIGN_CENTER
        Icon::AlignRight => '\u{F0543}', // ph.TEXT_ALIGN_RIGHT
        Icon::AlignJustify => '\u{F0541}', // ph.TEXT_ALIGN_JUSTIFY
        Icon::AlignAuto => '\u{F1D70}', // tb.TEXT_DIRECTION_LTR
        Icon::VTop => '\u{F0C1E}', // tb.ALIGN_BOX_CENTER_TOP
        Icon::VMiddle => '\u{F0C1C}', // tb.ALIGN_BOX_CENTER_MIDDLE
        Icon::VBottom => '\u{F0C1B}', // tb.ALIGN_BOX_CENTER_BOTTOM
        Icon::ListStyle => '\u{F0352}', // ph.LIST_BULLETS
        Icon::FileMissing => '\u{F0243}', // ph.FILE_IMAGE (the image pane's File Info: the picture's file)
        Icon::Replace => '\u{F0282}', // ph.FOLDER_OPEN
        Icon::AutoCrop => '\u{F049D}', // ph.SELECTION
        Icon::CaretLeft => '\u{F0127}', // ph.CARET_LEFT
        Icon::CaretRight => '\u{F012C}', // ph.CARET_RIGHT
        Icon::BorderAll => '\u{F0DEC}', // tb.BORDER_ALL
        Icon::BorderInside => '\u{F0DF5}', // tb.BORDER_INNER
        Icon::BorderOutside => '\u{F0DF9}', // tb.BORDER_OUTER
        Icon::BorderLeft => '\u{F0DF7}', // tb.BORDER_LEFT
        Icon::BorderCenter => '\u{F0E02}', // tb.BORDER_VERTICAL
        Icon::BorderRight => '\u{F0DFC}', // tb.BORDER_RIGHT
        Icon::BorderTop => '\u{F0E01}', // tb.BORDER_TOP
        Icon::BorderMiddle => '\u{F0DF4}', // tb.BORDER_HORIZONTAL
        Icon::BorderBottom => '\u{F0DEE}', // tb.BORDER_BOTTOM
        Icon::Reverse => '\u{F007F}', // ph.ARROWS_LEFT_RIGHT
        Icon::RotateCw => '\u{F003C}', // ph.ARROW_CLOCKWISE
        Icon::RotateCcw => '\u{F003D}', // ph.ARROW_COUNTER_CLOCKWISE
        Icon::ArrowRight => '\u{F0060}', // ph.ARROW_RIGHT
        Icon::ArrowLeft => '\u{F0057}', // ph.ARROW_LEFT
        Icon::ArrowDown => '\u{F0040}', // ph.ARROW_DOWN
        Icon::ArrowUp => '\u{F0075}', // ph.ARROW_UP
        Icon::ArrowDownRight => '\u{F003F}', // ph.ARROW_DOWN_RIGHT
        Icon::ArrowDownLeft => '\u{F003E}', // ph.ARROW_DOWN_LEFT
        Icon::ArrowUpRight => '\u{F0074}', // ph.ARROW_UP_RIGHT
        Icon::ArrowUpLeft => '\u{F0073}', // ph.ARROW_UP_LEFT
        Icon::Eyedropper => '\u{F0225}', // ph.EYEDROPPER
        _ => return None,
    })
}

/// The size Format panel icons are drawn at (their em; the ink is about 16 points across,
/// as the drawn icons they replace were).
pub const PANEL: f32 = 20.0;

/// A Format panel icon, centred in `cell` (a segment, a button) at [`PANEL`] size.
pub fn panel(painter: &Painter, cell: Rect, icon: Icon, color: Color32) {
    draw(painter, Rect::from_center_size(cell.center(), vec2(PANEL, PANEL)), icon, color);
}

/// The icon's character, for a label or a menu item's text (Bramble Icons is the last
/// fallback of the interface fonts, so it draws in any text).
pub fn text(icon: Icon) -> String {
    glyph(icon).map(String::from).unwrap_or_default()
}

/// Color Sliders: three bars in red, green and blue, each with a white knob (the Mac's).
fn color_sliders(painter: &Painter, r: Rect) {
    let k = r.width() / 24.0;
    for (i, c) in [Color32::from_rgb(0xff, 0x3b, 0x30), Color32::from_rgb(0x34, 0xc7, 0x59), Color32::from_rgb(0x0a, 0x84, 0xff)].into_iter().enumerate() {
        let y = r.min.y + (6.0 + 6.0 * i as f32) * k;
        let bar = Rect::from_min_max(pos2(r.min.x + 3.0 * k, y - 1.75 * k), pos2(r.max.x - 3.0 * k, y + 1.75 * k));
        painter.rect_filled(bar, 1.75 * k, c);
        let kx = r.min.x + [15.0, 9.0, 13.0][i] * k;
        painter.circle_filled(pos2(kx, y), 2.4 * k, Color32::WHITE);
        painter.circle_stroke(pos2(kx, y), 2.4 * k, Stroke::new(0.8 * k, Color32::from_black_alpha(90)));
    }
}

/// Color Palettes: Phosphor's four squares, filled red, green, yellow and blue (the Mac's).
fn color_palettes(painter: &Painter, r: Rect) {
    let k = r.width() / 24.0;
    let cols = [Color32::from_rgb(0xff, 0x3b, 0x30), Color32::from_rgb(0x34, 0xc7, 0x59), Color32::from_rgb(0xff, 0xcc, 0x00), Color32::from_rgb(0x0a, 0x84, 0xff)];
    for (i, c) in cols.into_iter().enumerate() {
        let (cx, cy) = (if i % 2 == 0 { 7.5 } else { 16.5 }, if i < 2 { 7.5 } else { 16.5 });
        let sq = Rect::from_center_size(pos2(r.min.x + cx * k, r.min.y + cy * k), vec2(7.5 * k, 7.5 * k));
        painter.rect_filled(sq, 1.5 * k, c);
    }
}

/// Colors' icon: a colour wheel, white at the centre (the Mac's).
fn color_wheel(painter: &Painter, r: Rect) {
    let c = r.center();
    let rad = r.width() * 9.0 / 24.0; // as wide as the font's round icons (Record, Chart)
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, Color32::WHITE);
    let n = 48;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (sn, cs) = a.sin_cos();
        mesh.colored_vertex(pos2(c.x + rad * cs, c.y + rad * sn), egui::ecolor::Hsva::new(i as f32 / n as f32, 0.85, 1.0, 1.0).into());
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn p(r: Rect, x: f32, y: f32) -> Pos2 {
    // x, y in a 0..24 design grid
    pos2(r.min.x + x / 24.0 * r.width(), r.min.y + y / 24.0 * r.height())
}

fn rrect(painter: &Painter, r: Rect, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, s: Stroke) {
    let k = r.width() / 24.0;
    painter.rect_stroke(Rect::from_min_max(p(r, x0, y0), p(r, x1, y1)), radius * k, s, egui::StrokeKind::Middle);
}

fn line(painter: &Painter, r: Rect, pts: &[(f32, f32)], s: Stroke) {
    painter.add(Shape::line(pts.iter().map(|(x, y)| p(r, *x, *y)).collect(), s));
}

fn arc(r: Rect, cx: f32, cy: f32, rad: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = 24;
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            p(r, cx + rad * a.cos(), cy + rad * a.sin())
        })
        .collect()
}

pub fn draw(painter: &Painter, r: Rect, icon: Icon, color: Color32) {
    match icon {
        Icon::Palette => return color_wheel(painter, r),
        Icon::ColorSliders => return color_sliders(painter, r),
        Icon::ColorPalettes => return color_palettes(painter, r),
        _ => {}
    }
    if let Some(ch) = glyph(icon) {
        let fam = egui::FontFamily::Name(FAMILY.into());
        if painter.ctx().fonts(|f| f.definitions().families.contains_key(&fam)) {
            // as Post draws the same font: one size for every icon (the font's 24-unit grid on
            // `r`, the icon set being drawn to look alike at one size), a whole number of pixels,
            // centred on the icon's own ink and put on the pixel grid, so it stays sharp
            let ppp = painter.ctx().pixels_per_point();
            let size = (r.width() * ppp).round() / ppp;
            let galley = painter.layout_no_wrap(ch.to_string(), egui::FontId::new(size, fam), color);
            let ink = galley.rows.iter().flat_map(|row| row.row.glyphs.iter().map(move |g| (row.pos, g))).fold(Rect::NOTHING, |acc, (rp, g)| {
                if g.uv_rect.is_nothing() {
                    acc
                } else {
                    acc.union(Rect::from_min_size(rp + g.pos.to_vec2() + g.uv_rect.offset, g.uv_rect.size))
                }
            });
            let ink = if ink.is_positive() { ink } else { Rect::from_min_size(Pos2::ZERO, galley.size()) };
            // (and a nudge for an icon whose weight sits off its box's centre, so it reads centred)
            let at = r.center() - ink.center().to_vec2() + optical(icon) * size / 24.0;
            let at = pos2((at.x * ppp).round() / ppp, (at.y * ppp).round() / ppp);
            painter.galley(at, galley, color);
            return;
        }
    }
    let icon = match icon {
        Icon::Insert | Icon::InsertText | Icon::AddPage => Icon::AddSlide,
        Icon::Category | Icon::WordCount | Icon::ObjectList => Icon::List,
        Icon::Pivot => Icon::Table,
        Icon::Organize => Icon::Sliders,
        Icon::TrackChanges => Icon::Comment,
        other => other,
    };
    let k = r.width() / 24.0;
    let s = Stroke::new((1.6 * k).max(1.2), color);
    use std::f32::consts::PI;
    match icon {
        Icon::Projector => {
            // roller, screen, the picture on it, the pull cord
            line(painter, r, &[(2.0, 4.0), (22.0, 4.0)], Stroke::new(s.width * 1.5, color));
            rrect(painter, r, 4.0, 4.0, 20.0, 16.5, 1.0, s);
            painter.add(Shape::line(arc(r, 8.8, 10.8, 2.6, -PI / 2.0, 1.5 * PI), Stroke::new(s.width * 0.9, color)));
            line(painter, r, &[(8.8, 8.2), (8.8, 10.8), (11.4, 10.8)], Stroke::new(s.width * 0.9, color));
            for (x, top) in [(14.0, 11.0), (16.2, 8.5)] {
                line(painter, r, &[(x, 13.6), (x, top)], Stroke::new(s.width * 1.1, color));
            }
            line(painter, r, &[(12.0, 16.5), (12.0, 19.5)], Stroke::new(s.width * 0.8, color));
            painter.circle_filled(p(r, 12.0, 20.3), 1.1 * k, color);
        }
        Icon::Sidebar => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 3.0, s);
            line(painter, r, &[(9.0, 5.0), (9.0, 19.0)], s);
            for y in [8.5, 11.0, 13.5] {
                line(painter, r, &[(5.0, y), (7.0, y)], Stroke::new(s.width * 0.9, color));
            }
        }
        Icon::Play => {
            let pts = vec![p(r, 7.5, 5.0), p(r, 19.0, 12.0), p(r, 7.5, 19.0)];
            painter.add(Shape::convex_polygon(pts, color, Stroke::new(1.0 * k, color)));
        }
        Icon::AddSlide => {
            rrect(painter, r, 3.5, 5.0, 20.5, 19.0, 2.5, s);
            line(painter, r, &[(12.0, 8.5), (12.0, 15.5)], s);
            line(painter, r, &[(8.5, 12.0), (15.5, 12.0)], s);
        }
        Icon::Table => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 2.0, s);
            line(painter, r, &[(3.0, 9.5), (21.0, 9.5)], s);
            line(painter, r, &[(3.0, 14.25), (21.0, 14.25)], s);
            line(painter, r, &[(9.0, 9.5), (9.0, 19.0)], s);
            line(painter, r, &[(15.0, 9.5), (15.0, 19.0)], s);
        }
        Icon::Chart => {
            // pie with one slice pulled to the centre
            painter.add(Shape::line(arc(r, 12.0, 12.0, 8.0, -PI / 2.0 + 0.0, 1.5 * PI), s));
            line(painter, r, &[(12.0, 4.0), (12.0, 12.0), (19.0, 15.5)], s);
        }
        Icon::Text => {
            // "A" in a frame with corner marks
            for (x, y, dx, dy) in [(3.5, 5.0, 1.0, 1.0), (20.5, 5.0, -1.0, 1.0), (3.5, 19.0, 1.0, -1.0), (20.5, 19.0, -1.0, -1.0)] {
                line(painter, r, &[(x + 2.5 * dx, y), (x, y), (x, y + 2.5 * dy)], s);
            }
            line(painter, r, &[(8.5, 16.0), (12.0, 7.5), (15.5, 16.0)], s);
            line(painter, r, &[(9.8, 13.0), (14.2, 13.0)], s);
        }
        Icon::Shape => {
            rrect(painter, r, 3.5, 3.5, 15.0, 15.0, 2.5, s);
            painter.circle_stroke(p(r, 14.5, 14.5), 6.0 * k, s);
        }
        Icon::Media => {
            // paper clip
            let mut pts = arc(r, 12.0, 6.5, 3.0, PI, 2.0 * PI);
            pts.insert(0, p(r, 9.0, 17.0));
            pts.push(p(r, 15.0, 16.5));
            pts.extend(arc(r, 12.0, 16.5, 3.0, 0.0, PI));
            pts.push(p(r, 9.0, 8.0));
            pts.extend(arc(r, 10.5, 8.0, 1.5, PI, 2.0 * PI));
            pts.push(p(r, 12.0, 16.0));
            painter.add(Shape::line(pts, s));
        }
        Icon::Comment => {
            rrect(painter, r, 3.5, 4.5, 20.5, 16.5, 3.0, s);
            line(painter, r, &[(8.0, 16.5), (7.5, 20.0), (11.5, 16.5)], s);
            line(painter, r, &[(7.5, 8.5), (16.5, 8.5)], s);
            line(painter, r, &[(7.5, 12.0), (14.0, 12.0)], s);
        }
        Icon::Share => {
            line(painter, r, &[(9.0, 9.5), (6.0, 9.5), (6.0, 20.5), (18.0, 20.5), (18.0, 9.5), (15.0, 9.5)], s);
            line(painter, r, &[(12.0, 3.5), (12.0, 14.5)], s);
            line(painter, r, &[(8.5, 7.0), (12.0, 3.5), (15.5, 7.0)], s);
        }
        Icon::Format => {
            // paintbrush
            line(painter, r, &[(17.5, 3.5), (20.5, 6.5), (12.5, 14.5), (9.5, 11.5), (17.5, 3.5)], s);
            line(painter, r, &[(9.5, 11.5), (6.0, 13.0), (4.0, 20.0), (11.0, 18.0), (12.5, 14.5)], s);
        }
        Icon::Animate => {
            line(painter, r, &[(12.0, 3.5), (20.5, 12.0), (12.0, 20.5), (3.5, 12.0), (12.0, 3.5)], s);
            line(painter, r, &[(15.0, 3.5), (23.0, 11.5)], Stroke::new(s.width * 0.8, color));
        }
        Icon::Document => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 2.5, s);
            painter.rect_filled(Rect::from_min_max(p(r, 6.5, 8.5), p(r, 17.5, 15.5)), 1.0 * k, color);
        }
        Icon::ChevronDown => {
            line(painter, r, &[(7.0, 9.5), (12.0, 14.5), (17.0, 9.5)], s);
        }
        Icon::Print => {
            rrect(painter, r, 3.5, 9.0, 20.5, 17.0, 2.0, s);
            rrect(painter, r, 7.0, 4.0, 17.0, 9.0, 0.5, s);
            rrect(painter, r, 7.0, 14.0, 17.0, 20.5, 0.5, s);
        }
        Icon::Search => {
            painter.circle_stroke(p(r, 10.5, 10.5), 6.0 * k, s);
            line(painter, r, &[(15.0, 15.0), (20.5, 20.5)], s);
        }
        Icon::Line => line(painter, r, &[(5.0, 19.0), (19.0, 5.0)], s),
        Icon::Highlight => {
            line(painter, r, &[(6.0, 18.0), (16.0, 8.0), (18.5, 10.5), (8.5, 20.5), (6.0, 18.0)], s);
            line(painter, r, &[(4.0, 21.0), (20.0, 21.0)], s);
        }
        Icon::Gallery => {
            rrect(painter, r, 4.0, 5.0, 20.0, 15.0, 1.5, s);
            for x in [8.0, 12.0, 16.0] {
                painter.circle_filled(p(r, x, 19.0), 0.9 * k, color);
            }
        }
        Icon::WebVideo => {
            painter.add(Shape::line(arc(r, 12.0, 12.0, 8.0, 0.0, 2.0 * PI), s));
            painter.add(Shape::convex_polygon(vec![p(r, 10.0, 8.5), p(r, 15.5, 12.0), p(r, 10.0, 15.5)], color, Stroke::NONE));
        }
        Icon::LiveVideo => {
            rrect(painter, r, 3.0, 8.0, 15.0, 17.0, 2.0, s);
            line(painter, r, &[(15.0, 11.0), (20.5, 8.0), (20.5, 17.0), (15.0, 14.0)], s);
            painter.circle_stroke(p(r, 6.5, 5.5), 1.8 * k, s);
            painter.circle_stroke(p(r, 11.5, 5.5), 1.8 * k, s);
        }
        Icon::Audio => {
            for (i, hgt) in [3.0, 7.0, 11.0, 7.0, 4.0, 9.0, 5.0].iter().enumerate() {
                let x = 5.0 + i as f32 * 2.3;
                line(painter, r, &[(x, 12.0 - hgt / 2.0), (x, 12.0 + hgt / 2.0)], s);
            }
        }
        Icon::File => {
            line(painter, r, &[(6.0, 3.5), (14.0, 3.5), (18.5, 8.0), (18.5, 20.5), (6.0, 20.5), (6.0, 3.5)], s);
            line(painter, r, &[(14.0, 3.5), (14.0, 8.0), (18.5, 8.0)], s);
        }
        Icon::LayerForward | Icon::LayerFront | Icon::LayerBackward | Icon::LayerBack => {
            let solid_top = matches!(icon, Icon::LayerForward | Icon::LayerFront);
            let n = if matches!(icon, Icon::LayerFront | Icon::LayerBack) { 3 } else { 2 };
            for i in 0..n {
                let y = 8.0 + i as f32 * 4.0;
                let pts = vec![p(r, 4.0, y), p(r, 12.0, y - 4.0), p(r, 20.0, y), p(r, 12.0, y + 4.0)];
                let solid = (solid_top && i == 0) || (!solid_top && i == n - 1);
                if solid {
                    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
                } else {
                    painter.add(Shape::closed_line(pts, s));
                }
            }
        }
        Icon::AlignObjects => {
            line(painter, r, &[(12.0, 3.5), (12.0, 20.5)], s);
            rrect(painter, r, 6.0, 6.0, 18.0, 10.0, 1.0, s);
            rrect(painter, r, 8.0, 14.0, 16.0, 18.0, 1.0, s);
        }
        Icon::Distribute => {
            line(painter, r, &[(4.0, 4.0), (4.0, 20.0)], s);
            line(painter, r, &[(20.0, 4.0), (20.0, 20.0)], s);
            rrect(painter, r, 9.0, 7.0, 15.0, 17.0, 1.0, s);
        }
        Icon::FlipH => {
            line(painter, r, &[(12.0, 3.5), (12.0, 20.5)], Stroke::new(s.width * 0.7, color));
            painter.add(Shape::convex_polygon(vec![p(r, 10.0, 6.0), p(r, 10.0, 18.0), p(r, 4.0, 18.0)], color, Stroke::NONE));
            painter.add(Shape::closed_line(vec![p(r, 14.0, 6.0), p(r, 14.0, 18.0), p(r, 20.0, 18.0)], s));
        }
        Icon::FlipV => {
            line(painter, r, &[(3.5, 12.0), (20.5, 12.0)], Stroke::new(s.width * 0.7, color));
            painter.add(Shape::convex_polygon(vec![p(r, 6.0, 10.0), p(r, 18.0, 10.0), p(r, 18.0, 4.0)], color, Stroke::NONE));
            painter.add(Shape::closed_line(vec![p(r, 6.0, 14.0), p(r, 18.0, 14.0), p(r, 18.0, 20.0)], s));
        }
        Icon::List => {
            for y in [7.0, 12.0, 17.0] {
                painter.circle_filled(p(r, 5.0, y), 1.0 * k, color);
                line(painter, r, &[(8.5, y), (20.0, y)], s);
            }
        }
        Icon::Palette => {
            painter.add(Shape::line(arc(r, 12.0, 12.0, 8.5, 0.3, 2.0 * PI - 0.6), s));
            for (x, y) in [(8.0, 9.0), (12.0, 7.0), (16.0, 9.0), (8.5, 14.0)] {
                painter.circle_filled(p(r, x, y), 1.2 * k, color);
            }
        }
        Icon::Sliders => {
            for (y, x) in [(7.0, 15.0), (12.0, 9.0), (17.0, 13.0)] {
                line(painter, r, &[(4.0, y), (20.0, y)], s);
                painter.circle_filled(p(r, x, y), 1.8 * k, color);
            }
        }
        Icon::Music => {
            line(painter, r, &[(10.0, 18.0), (10.0, 5.0), (17.0, 7.0)], s);
            painter.circle_filled(p(r, 8.0, 18.0), 2.5 * k, color);
        }
        Icon::Photo => {
            rrect(painter, r, 3.5, 6.0, 17.5, 18.0, 1.5, s);
            rrect(painter, r, 6.5, 3.5, 20.5, 15.5, 1.5, s);
        }
        Icon::Mic => {
            rrect(painter, r, 9.0, 3.5, 15.0, 14.0, 3.0, s);
            painter.add(Shape::line(arc(r, 12.0, 11.0, 6.0, 0.0, PI), s));
            line(painter, r, &[(12.0, 17.0), (12.0, 20.5)], s);
        }
        Icon::PlayWindow => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 2.5, s);
            line(painter, r, &[(3.0, 8.5), (21.0, 8.5)], s);
            painter.add(Shape::convex_polygon(vec![p(r, 10.0, 11.0), p(r, 15.5, 14.0), p(r, 10.0, 17.0)], color, Stroke::NONE));
        }
        Icon::Rehearse => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 3.0, s);
            painter.add(Shape::convex_polygon(vec![p(r, 9.5, 8.5), p(r, 16.0, 12.0), p(r, 9.5, 15.5)], color, Stroke::NONE));
        }
        Icon::Layouts => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 2.0, s);
            rrect(painter, r, 6.0, 8.0, 18.0, 11.0, 1.0, s);
            line(painter, r, &[(6.0, 14.0), (18.0, 14.0)], s);
            line(painter, r, &[(6.0, 16.5), (14.0, 16.5)], s);
        }
        Icon::Skip => {
            painter.add(Shape::line(arc(r, 12.0, 14.0, 7.0, PI, 2.0 * PI), s));
            line(painter, r, &[(16.0, 14.0), (19.0, 14.0), (19.0, 11.0)], s);
            painter.circle_filled(p(r, 12.0, 17.0), 1.5 * k, color);
        }
        Icon::Record => {
            painter.circle_stroke(p(r, 12.0, 12.0), 8.0 * k, s);
            painter.circle_filled(p(r, 12.0, 12.0), 4.0 * k, color);
        }
        Icon::Group => {
            rrect(painter, r, 4.0, 4.0, 20.0, 20.0, 3.0, s);
            rrect(painter, r, 8.0, 8.0, 16.0, 16.0, 1.5, s);
        }
        Icon::Ungroup => {
            for (x, y) in [(4.0, 4.0), (16.0, 4.0), (4.0, 16.0), (16.0, 16.0)] {
                rrect(painter, r, x, y, x + 4.0, y + 4.0, 1.0, s);
            }
            rrect(painter, r, 9.0, 9.0, 15.0, 15.0, 1.5, s);
        }
        Icon::Bigger | Icon::Smaller | Icon::Superscript | Icon::Subscript | Icon::Fonts => {
            let (big, small, dy) = match icon {
                Icon::Bigger => ("A", "+", 0.0),
                Icon::Smaller => ("A", "−", 0.0),
                Icon::Superscript => ("A", "1", -5.0),
                Icon::Subscript => ("A", "1", 5.0),
                _ => ("Aa", "", 0.0),
            };
            let f = egui::FontId::proportional(13.0 * k);
            painter.text(p(r, if small.is_empty() { 12.0 } else { 10.0 }, 12.5), egui::Align2::CENTER_CENTER, big, f, color);
            if !small.is_empty() {
                painter.text(p(r, 18.0, 12.0 + dy), egui::Align2::CENTER_CENTER, small, egui::FontId::proportional(8.5 * k), color);
            }
        }
        Icon::Outdent | Icon::Indent => {
            for y in [5.0, 19.0] {
                line(painter, r, &[(4.0, y), (20.0, y)], s);
            }
            for y in [10.0, 14.0] {
                line(painter, r, &[(11.0, y), (20.0, y)], s);
            }
            let pts = if icon == Icon::Indent { vec![p(r, 4.0, 9.0), p(r, 8.0, 12.0), p(r, 4.0, 15.0)] } else { vec![p(r, 8.0, 9.0), p(r, 4.0, 12.0), p(r, 8.0, 15.0)] };
            painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Connect => {
            painter.circle_stroke(p(r, 6.5, 17.5), 2.5 * k, s);
            painter.circle_stroke(p(r, 17.5, 6.5), 2.5 * k, s);
            line(painter, r, &[(8.5, 15.5), (15.5, 8.5)], s);
        }
        Icon::CopyStyle | Icon::PasteStyle => {
            // eyedropper
            line(painter, r, &[(5.0, 19.0), (14.0, 10.0)], s);
            rrect(painter, r, 13.0, 5.0, 19.0, 11.0, 2.5, s);
            if icon == Icon::PasteStyle {
                painter.circle_filled(p(r, 5.0, 19.0), 2.0 * k, color);
            }
        }
        Icon::Guides => {
            line(painter, r, &[(12.0, 3.0), (12.0, 21.0)], s);
            line(painter, r, &[(3.0, 12.0), (21.0, 12.0)], s);
            rrect(painter, r, 7.0, 7.0, 17.0, 17.0, 1.0, Stroke::new(s.width * 0.7, color));
        }
        Icon::Mask => {
            line(painter, r, &[(7.0, 3.0), (7.0, 17.0), (21.0, 17.0)], s);
            line(painter, r, &[(3.0, 7.0), (17.0, 7.0), (17.0, 21.0)], s);
        }
        Icon::RemoveBg => {
            rrect(painter, r, 3.0, 5.0, 21.0, 19.0, 2.0, s);
            for (x, y) in [(5.0, 7.0), (9.0, 11.0), (5.0, 15.0), (13.0, 7.0), (17.0, 11.0), (13.0, 15.0)] {
                painter.rect_filled(Rect::from_min_max(p(r, x, y), p(r, x + 2.5, y + 2.5)), 0.0, color);
            }
        }
        Icon::Lock | Icon::Unlock => {
            rrect(painter, r, 6.0, 11.0, 18.0, 20.0, 2.0, s);
            let a1 = if icon == Icon::Lock { 2.0 * PI } else { 1.75 * PI };
            let mut pts = vec![p(r, 8.5, 11.0)];
            pts.extend(arc(r, 12.0, 7.5, 3.5, PI, a1));
            if icon == Icon::Lock {
                pts.push(p(r, 15.5, 11.0));
            }
            painter.add(Shape::line(pts, s));
        }
        Icon::Link => {
            painter.circle_stroke(p(r, 12.0, 12.0), 8.0 * k, s);
            line(painter, r, &[(8.5, 15.5), (15.5, 8.5)], s);
            line(painter, r, &[(11.0, 8.5), (15.5, 8.5), (15.5, 13.0)], s);
        }
        Icon::Menu => {
            for y in [7.0, 12.0, 17.0] {
                line(painter, r, &[(4.5, y), (19.5, y)], s);
            }
        }
        Icon::Undo | Icon::Redo => {
            // a hooked arrow: back along the top, curling down and round
            let flip = |x: f32| if icon == Icon::Redo { 24.0 - x } else { x };
            let pts: Vec<(f32, f32)> = (0..=12).map(|k| {
                let a = -PI / 2.0 + PI * k as f32 / 12.0;
                (flip(13.0 + 6.0 * a.cos()), 13.0 + 5.0 * a.sin())
            }).collect();
            line(painter, r, &[(flip(6.0), 8.0), (flip(13.0), 8.0)], s);
            line(painter, r, &pts, s);
            line(painter, r, &[(flip(13.0), 18.0), (flip(8.0), 18.0)], s);
            line(painter, r, &[(flip(9.5), 4.5), (flip(6.0), 8.0), (flip(9.5), 11.5)], s);
        }
        Icon::Overflow => {
            line(painter, r, &[(6.0, 7.0), (11.0, 12.0), (6.0, 17.0)], s);
            line(painter, r, &[(13.0, 7.0), (18.0, 12.0), (13.0, 17.0)], s);
        }
        Icon::Smiley => {
            painter.circle_stroke(p(r, 12.0, 12.0), 8.0 * k, s);
            painter.circle_filled(p(r, 9.5, 10.0), 1.0 * k, color);
            painter.circle_filled(p(r, 14.5, 10.0), 1.0 * k, color);
            painter.add(Shape::line(arc(r, 12.0, 12.5, 3.5, 0.3, PI - 0.3), s));
        }
        // Bold / Italic / Underline / Strikethrough: the letters, as they were (the user kept these)
        Icon::Bold | Icon::Underline | Icon::Strike => {
            let c = r.center();
            let font = if icon == Icon::Bold { egui::FontId::new(15.0, egui::FontFamily::Name("bold".into())) } else { egui::FontId::proportional(15.0) };
            let lab = match icon { Icon::Bold => "B", Icon::Underline => "U", _ => "S" };
            let g = painter.layout_no_wrap(lab.to_string(), font, color);
            let pos = c - g.size() / 2.0;
            painter.galley(pos, g.clone(), color);
            if icon == Icon::Underline {
                painter.line_segment([pos2(pos.x, pos.y + g.size().y - 2.0), pos2(pos.x + g.size().x, pos.y + g.size().y - 2.0)], Stroke::new(1.2, color));
            }
            if icon == Icon::Strike {
                painter.line_segment([pos2(pos.x - 1.0, c.y), pos2(pos.x + g.size().x + 1.0, c.y)], Stroke::new(1.2, color));
            }
        }
        Icon::Italic => {
            // a slanted I
            let c = r.center();
            painter.line_segment([pos2(c.x + 2.5, c.y - 6.0), pos2(c.x - 2.5, c.y + 6.0)], Stroke::new(1.4, color));
        }
        // (drawn as the icons they stand in for, above)
        Icon::FontGear | Icon::Plus | Icon::Minus | Icon::Check | Icon::Close | Icon::AlignLeft | Icon::AlignCenter | Icon::AlignRight | Icon::AlignJustify | Icon::AlignAuto | Icon::VTop | Icon::VMiddle | Icon::VBottom | Icon::ListStyle | Icon::FileMissing | Icon::Replace | Icon::AutoCrop | Icon::CaretLeft | Icon::CaretRight | Icon::BorderAll | Icon::BorderInside | Icon::BorderOutside | Icon::BorderLeft | Icon::BorderCenter | Icon::BorderRight | Icon::BorderTop | Icon::BorderMiddle | Icon::BorderBottom | Icon::Reverse | Icon::RotateCw | Icon::RotateCcw | Icon::ArrowRight | Icon::ArrowLeft | Icon::ArrowDown | Icon::ArrowUp | Icon::ArrowDownRight | Icon::ArrowDownLeft | Icon::ArrowUpRight | Icon::ArrowUpLeft | Icon::Eyedropper | Icon::ColorSliders | Icon::ColorPalettes => {}
        Icon::Insert | Icon::InsertText | Icon::AddPage | Icon::Category | Icon::Pivot | Icon::Organize | Icon::TrackChanges | Icon::WordCount | Icon::ObjectList => {}
    }
}

/// The icon Keynote 15.4 shows next to a menu item (only some items have one).
pub fn menu_icon(label: &str) -> Option<Icon> {
    Some(match label {
        "Share…" => Icon::Share,
        "Print…" => Icon::Print,
        "Find" => Icon::Search,
        "Table" => Icon::Table,
        "Chart" => Icon::Chart,
        "Text" => Icon::Text,
        "Shape" => Icon::Shape,
        "Line" => Icon::Line,
        "Highlight" => Icon::Highlight,
        "Comment" => Icon::Comment,
        "Image Gallery" => Icon::Gallery,
        "Web Video…" => Icon::WebVideo,
        "Live Video" | "Show Live Video Preview" => Icon::LiveVideo,
        "Record Audio" => Icon::Audio,
        "Choose File" => Icon::File,
        "New Slide" => Icon::AddSlide,
        "Bring Forward" => Icon::LayerForward,
        "Bring to Front" => Icon::LayerFront,
        "Send Backward" => Icon::LayerBackward,
        "Send to Back" => Icon::LayerBack,
        "Show Arrange Tools" => Icon::LayerFront,
        "Align Objects" => Icon::AlignObjects,
        "Distribute Objects" => Icon::Distribute,
        "Flip Horizontally" => Icon::FlipH,
        "Flip Vertically" => Icon::FlipV,
        "Show Build Order" => Icon::List,
        "Show Colors" => Icon::Palette,
        "Show Adjust Image" => Icon::Sliders,
        "Show Music Browser" => Icon::Music,
        "Show Photo and Video Browser" => Icon::Photo,
        "Start Dictation" => Icon::Mic,
        "Emoji & Symbols" => Icon::Smiley,
        "AutoFill" => Icon::Text,
        _ => return None,
    })
}

/// Paint a menu item's icon at the left of its row (`r` = the item's rect).
pub fn paint_menu_icon(ui: &egui::Ui, center: Pos2, icon: Icon, enabled: bool) {
    let col = if enabled { crate::theme::TEXT() } else { crate::theme::TEXT_DIM() };
    let ir = Rect::from_center_size(center, vec2(16.0, 16.0));
    draw(ui.painter(), ir, icon, col);
}

/// The vertical alignment buttons' icons (top, middle, bottom: `i` 0, 1, 2), as Apple's: a
/// line with arrows pointing at it, drawn with round caps and solid arrowheads.
pub fn valign(pt: &egui::Painter, r: egui::Rect, i: usize, col: egui::Color32) {
    let st = egui::Stroke::new(1.6, col);
    let c = r.center();
    let half = 7.0;
    // an arrow whose tip touches `tip` (pointing up when `up`)
    let arrow = |tip_y: f32, tail_y: f32| {
        let dir = if tail_y > tip_y { 1.0 } else { -1.0 };
        let head = 4.5;
        let base = tip_y + dir * head;
        pt.line_segment([egui::pos2(c.x, base), egui::pos2(c.x, tail_y)], st);
        pt.circle_filled(egui::pos2(c.x, tail_y), st.width / 2.0, col);
        pt.add(egui::Shape::convex_polygon(vec![egui::pos2(c.x, tip_y), egui::pos2(c.x + 3.6, base + dir * 0.4), egui::pos2(c.x - 3.6, base + dir * 0.4)], col, egui::Stroke::NONE));
    };
    let bar = |y: f32| {
        pt.line_segment([egui::pos2(c.x - half, y), egui::pos2(c.x + half, y)], st);
        for x in [c.x - half, c.x + half] {
            pt.circle_filled(egui::pos2(x, y), st.width / 2.0, col);
        }
    };
    match i {
        0 => {
            bar(c.y - 7.0);
            arrow(c.y - 5.0, c.y + 7.0);
        }
        1 => {
            bar(c.y);
            arrow(c.y - 2.0, c.y - 8.5);
            arrow(c.y + 2.0, c.y + 8.5);
        }
        _ => {
            bar(c.y + 7.0);
            arrow(c.y + 5.0, c.y - 7.0);
        }
    }
}
