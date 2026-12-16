//! Tables in a document (the TST engine Keydeck and Values use), with Keydeck's table chrome:
//! a selected table shows column letter / row number tabs (click to select, drag across to
//! select more, drag selected rows to move them, chevron or right-click for the row / column
//! menu, drag the lines between tabs to resize), a round corner button (click: the whole table,
//! drag: move it), "||" / "=" buttons adding columns / rows (click: a count stepper, drag: add
//! or take away), its borders drag to resize a row / column, and the selected cells show a
//! yellow autofill dot. Click a selected table to select a cell, drag across cells to select a
//! range; arrows / Tab move, typing or Return edits the cell in place (Return enters it,
//! Shift+Return is a new line in the cell, a leading "=" makes a formula), Delete clears.

use egui::{vec2, Color32, Event, Key, Pos2, Rect, Sense, Stroke, StrokeKind};
use kn_ui::theme;
use pg_core::kn_format::ObjId;
use pg_core::kn_model::tablecells::CellInput;
use pg_core::kn_model::tableclip::{self, PasteMode, TableClip};
use pg_core::kn_model::tablerows::Axis;
use pg_core::kn_model::{Drawable, DrawableKind, TableData};

use crate::app::{App, Sel};

#[derive(Default)]
struct TableUi {
    /// The cell being edited: (table, row, col, text, first frame).
    cell: Option<(ObjId, u32, u32, String, bool)>,
    /// A drag that began on a row / column tab: (table, rows?, first, last, moving rows?).
    tab_drag: Option<(ObjId, bool, u32, u32, bool)>,
    /// A border / tab line being dragged: (table, rows?, index, size before, pointer start).
    border_drag: Option<(ObjId, bool, u32, f32, Pos2)>,
    /// The open row / column tab menu: (table, rows?, index, where).
    tab_menu: Option<(ObjId, bool, u32, Pos2)>,
    /// The open add-rows / add-columns stepper: (table, rows?, where).
    add_stepper: Option<(ObjId, bool, Pos2)>,
    /// The autofill dot being dragged: (table, down? else right).
    fill_drag: Option<(ObjId, bool)>,
    /// Cells being selected by dragging: the table.
    cell_drag: Option<ObjId>,
    /// Where a run of Tab presses started: (table, row, column).
    tab_start: Option<(ObjId, u32, u32)>,
    /// The editor's wrapped line count last frame: when it changes the cell's text goes into
    /// the document so its row grows (or shrinks back) while typing, as in Pages.
    edit_rows: usize,
    /// The cell's text before live writes (Escape puts it back).
    edit_orig: Option<String>,
    /// The editor's selection last frame: byte range in its text.
    edit_sel: Option<(usize, usize)>,
    /// The second half of the cell being edited, when its row is split over two pages.
    edit_cont: Option<Rect>,
    /// The editor was opened by a double-click's press: its release, still to come, isn't a
    /// click outside the editor.
    edit_hold: bool,
    popup_opened: u64,
}

thread_local! {
    static UI: std::cell::RefCell<TableUi> = std::cell::RefCell::new(TableUi::default());
}

fn with<R>(f: impl FnOnce(&mut TableUi) -> R) -> R {
    UI.with(|u| f(&mut u.borrow_mut()))
}

/// The cell under page point `pt` of table `id`.
pub fn cell_at(app: &App, id: ObjId, pt: egui::Pos2) -> Option<(u32, u32)> {
    // (a table continued over pages: the part under the pointer, its row the table's own)
    let (d, t) = app.table_at(id, pt)?;
    let col = index_at(&t.col_widths, pt.x - d.geom.x, false)?;
    let row = index_at(&t.row_heights, pt.y - d.geom.y, false)?;
    let row = t.row_map.get(row as usize).copied().unwrap_or(row);
    Some((row, col))
}

/// The row / column a distance `v` along the sizes falls in (clamped to the ends with `clamp`).
fn index_at(sizes: &[f32], v: f32, clamp: bool) -> Option<u32> {
    if sizes.is_empty() {
        return None;
    }
    if v < 0.0 {
        return clamp.then_some(0);
    }
    let mut acc = 0.0;
    for (i, s) in sizes.iter().enumerate() {
        acc += s;
        if v < acc {
            return Some(i as u32);
        }
    }
    clamp.then_some(sizes.len() as u32 - 1)
}

fn select_range(app: &mut App, id: ObjId, anchor: (u32, u32), cursor: (u32, u32)) {
    app.sel = Some(Sel { table: id, anchor, cursor });
    app.cursor = None;
    app.canvas.obj = Some(id);
    app.canvas.objs = vec![id];
    app.insp_tab = crate::app::InspTab::Cell;
}

pub fn select_cell_at(app: &mut App, id: ObjId, pt: egui::Pos2) {
    commit(app);
    if let Some((r, c)) = cell_at(app, id, pt) {
        let (r, c) = part_row(app, id, r).and_then(|(t, lr)| t.merge_at(lr, c).map(|m| (t.row_map.get(m.row as usize).copied().unwrap_or(m.row), m.col))).unwrap_or((r, c));
        select_range(app, id, (r, c), (r, c));
        with(|u| u.tab_start = None);
    }
}

/// A press on a selected table: select that cell and follow the pointer to select a range.
pub fn press_cell(app: &mut App, id: ObjId, pt: egui::Pos2) {
    select_cell_at(app, id, pt);
    with(|u| u.cell_drag = Some(id));
}

/// Double-click: edit the cell under `pt`.
pub fn edit_cell_at(app: &mut App, id: ObjId, pt: egui::Pos2) {
    select_cell_at(app, id, pt);
    if let Some(s) = app.sel {
        open_editor(app, s.table, s.cursor.0, s.cursor.1, None);
        with(|u| u.edit_hold = true);
        // (editing the words: the inspector shows their Text tab, as Pages)
        app.insp_tab = crate::app::InspTab::Text;
    }
}

/// Shift-click: the selected cells reach to the cell under `pt`.
pub fn extend_to(app: &mut App, id: ObjId, pt: egui::Pos2) {
    commit(app);
    if let (Some((r, c)), Some(s)) = (cell_at(app, id, pt), app.sel) {
        app.sel = Some(Sel { cursor: (r, c), ..s });
    }
}

/// A cell's box inside the table (merged cells cover their span).
pub(crate) fn cell_box(t: &TableData, r: u32, c: u32) -> (f32, f32, f32, f32) {
    let (r1, c1) = t.merge_at(r, c).map(|m| (m.row + m.rows - 1, m.col + m.cols - 1)).unwrap_or((r, c));
    let x = t.col_widths.iter().take(c as usize).sum::<f32>();
    let y = t.row_heights.iter().take(r as usize).sum::<f32>();
    let w: f32 = t.col_widths.iter().skip(c as usize).take((c1 - c + 1) as usize).sum();
    let h: f32 = t.row_heights.iter().skip(r as usize).take((r1 - r + 1) as usize).sum();
    (x, y, w, h)
}

fn cell_text(t: &TableData, r: u32, c: u32) -> String {
    t.cells.get((r * t.cols + c) as usize).cloned().unwrap_or_default()
}

fn open_editor(app: &mut App, id: ObjId, r: u32, c: u32, typed: Option<String>) {
    let text = typed.unwrap_or_else(|| {
        let cur = table_cell_text(app, id, r, c);
        let f = app.doc().and_then(|d| d.formula_text(id, r, c));
        f.map(|f| if f.starts_with('=') { f } else { format!("={f}") }).unwrap_or(cur)
    });
    with(|u| u.cell = Some((id, r, c, text, true)));
}

/// The part of table `t` that shows its row `r` (a table continued over pages has one per
/// page, each with only its rows), and the row's place in it.
fn part_row(app: &App, t: ObjId, r: u32) -> Option<(&TableData, u32)> {
    let mut first = None;
    for d in app.drawables.iter().filter(|d| d.id == t) {
        let DrawableKind::Table(td) = &d.kind else { continue };
        if td.row_map.is_empty() {
            return Some((td, r));
        }
        if let Some(i) = td.row_map.iter().position(|m| *m == r) {
            return Some((td, i as u32));
        }
        first.get_or_insert(td);
    }
    first.map(|td| (td, r))
}

/// The table's row count (all its parts, when continued over pages).
fn table_rows(app: &App, t: ObjId) -> u32 {
    app.drawables
        .iter()
        .filter(|d| d.id == t)
        .filter_map(|d| match &d.kind {
            DrawableKind::Table(td) => Some(td.row_map.last().map_or(td.rows, |m| m + 1)),
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

/// The whole text of the table's cell (r, c): a row split over two pages shows only part of
/// its cells' text on each, so this reads the document, not a page's part.
fn table_cell_text(app: &App, t: ObjId, r: u32, c: u32) -> String {
    if let (Some(st), Some(d)) = (rich_storage(app, t, r, c), app.doc()) {
        return d.storage_text(st);
    }
    if let Some(d) = app.doc() {
        if let Some(whole) = pg_core::kn_model::scene::drawable(&d.file, t, pg_core::kn_model::text::TextContext { slide_number: 1 }) {
            if let DrawableKind::Table(td) = &whole.kind {
                return cell_text(td, r, c);
            }
        }
    }
    part_row(app, t, r).map(|(td, lr)| cell_text(td, lr, c)).unwrap_or_default()
}

/// The storage of cell (r, c) when it's a rich text cell (as Word cells mostly are).
fn rich_storage(app: &App, t: ObjId, r: u32, c: u32) -> Option<ObjId> {
    let (td, lr) = part_row(app, t, r)?;
    td.rich.get((lr * td.cols + c) as usize)?.as_ref().map(|b| b.storage)
}

/// Bold, italic … on the words selected in the cell being edited (a rich text cell): the typed
/// text written first, then the change on the selection only. False when there's no such
/// selection (the change is then the whole cells').
pub fn format_selection(app: &mut App, label: &str, change: &crate::text::CharChange) -> bool {
    let Some((id, r, c, text, _)) = with(|u| u.cell.clone()) else { return false };
    let Some((a, b)) = with(|u| u.edit_sel).filter(|(a, b)| a < b && *b <= text.len()) else { return false };
    let Some(st) = rich_storage(app, id, r, c) else { return false };
    let change = change.clone();
    app.edit(label, |d, h| {
        if d.storage_text(st) != text {
            let _ = write_typed(d, h, Some(st), id, r, c, &text);
        }
        pg_core::edit::set_char_props(d, h, st, a, b, &|cp| change.apply(cp));
    });
    app.flow_cache.forget_pieces();
    true
}

/// The character look of the words selected in the cell being edited (for the Text tab).
pub fn selection_char(app: &App) -> Option<pg_core::kn_model::CharStyle> {
    let (id, r, c, _, _) = with(|u| u.cell.clone())?;
    let (a, b) = with(|u| u.edit_sel).filter(|(a, b)| a < b)?;
    let st = rich_storage(app, id, r, c)?;
    let d = app.doc()?;
    let text = d.storage_text(st);
    let at = pg_core::kn_model::textedit::next_boundary_of(&text, a.min(text.len()));
    let _ = b;
    let ps = pg_core::edit::para_style_at(d, st, a);
    let cs = pg_core::edit::char_style_at(d, st, at);
    Some(pg_core::kn_model::style::char_style(&d.file, ps, cs))
}

/// Write text typed in the editor into cell (r, c). A rich text cell (`rich`, its storage)
/// changes only where the text differs, so its runs keep their fonts and sizes; any other cell
/// takes the text as typed (a number, a date …).
fn write_typed(d: &mut pg_core::kn_model::Document, h: &mut pg_core::kn_model::edit::History, rich: Option<ObjId>, t: ObjId, r: u32, c: u32, text: &str) -> Result<(), pg_core::kn_format::Error> {
    let Some(st) = rich else { return d.set_cell(h, t, r, c, &CellInput::parse(text)) };
    let old = d.storage_text(st);
    let pre = old.char_indices().zip(text.chars()).take_while(|((_, a), b)| a == b).last().map_or(0, |((i, a), _)| i + a.len_utf8());
    let suf = old[pre..].chars().rev().zip(text[pre..].chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
    d.replace_text(h, st, pre, old.len() - suf, &text[pre..text.len() - suf]);
    Ok(())
}

/// Write the cell being edited.
pub fn commit(app: &mut App) {
    let Some((t, r, c, text, _)) = with(|u| u.cell.take()) else { return };
    with(|u| u.edit_sel = None);
    let old = table_cell_text(app, t, r, c);
    let formula = app.doc().and_then(|d| d.formula_text(t, r, c));
    let same_formula = formula.as_ref().is_some_and(|f| text.trim_start().starts_with('=') && f.trim_start_matches('=') == text.trim().trim_start_matches('='));
    if (text == old && formula.is_none()) || same_formula {
        return;
    }
    let rich = rich_storage(app, t, r, c);
    let res = app.edit("Typing", |d, h| {
        if text.trim_start().starts_with('=') && text.trim().len() > 1 {
            d.set_formula_text(h, t, r, c, text.trim())
        } else {
            let r2 = write_typed(d, h, rich, t, r, c, &text);
            d.recalc_formulas(h, t);
            r2
        }
    });
    // (the page shapes the cell's words again: its cached lines are keyed by the table's
    // anchor, which typing doesn't change)
    app.flow_cache.forget_pieces();
    if let Some(Err(e)) = res {
        app.notify(format!("Couldn't change the cell: {e}"));
    }
}

pub fn editing() -> bool {
    with(|u| u.cell.is_some())
}

/// The selected cells as tab-separated text.
pub fn copy_cells(app: &App) -> Option<String> {
    let s = app.sel?;
    let (r0, c0, r1, c1) = s.block();
    let (_, t) = app.table(s.table)?;
    let tsv: Vec<String> = (r0..=r1).map(|r| (c0..=c1).map(|c| cell_text(t, r, c).replace('\n', " ")).collect::<Vec<_>>().join("\t")).collect();
    // (one empty cell is a line break: the clipboard drops an empty paste)
    Some(match tsv.join("\n") {
        t if t.is_empty() => "\n".to_string(),
        t => t,
    })
}

/// Copy / Cut: the selected cells on the clipboard as the suite's table (HTML, which Values,
/// Keydeck, Notes, LibreOffice and browsers read, with their values, formats and looks), and
/// their tab-separated text.
pub fn put_cells(app: &App, ctx: &egui::Context) -> bool {
    let Some(tsv) = copy_cells(app) else { return false };
    let clip = app.sel.and_then(|s| app.doc().and_then(|d| tableclip::read(d, s.table, s.block(), false)));
    // (egui would put its text over the HTML after the frame: one or the other)
    if !clip.is_some_and(|c| kn_ui::clipboard::set_html(&c.to_html(), &tsv)) {
        ctx.copy_text(tsv);
    }
    true
}

/// A table selected as an object, copied: the whole table on the clipboard (pasted in Letters or
/// another suite app it is a new table like it).
pub fn put_table(app: &App, ctx: &egui::Context, t: ObjId) -> bool {
    let Some(clip) = app.doc().and_then(|d| tableclip::read(d, t, (0, 0, 0, 0), true)) else { return false };
    let tsv = clip.tsv();
    if !kn_ui::clipboard::set_html(&clip.to_html(), &tsv) {
        ctx.copy_text(tsv);
    }
    true
}

/// The table on the system clipboard (copied in a suite app, LibreOffice, a web page).
pub fn clipboard_table() -> Option<TableClip> {
    let html = kn_ui::clipboard::html()?;
    if !tableclip::has_table(&html) {
        return None;
    }
    TableClip::from_html(&html)
}

/// A table from the clipboard pasted into the selected cells: values, formats, looks, borders
/// and merges, as Values pastes (from one cell the table grows to take it all).
pub fn paste_table_cells(app: &mut App, clip: &TableClip) {
    let Some(s) = app.sel else { return };
    let t = s.table;
    let res = app.edit("Paste", |d, h| tableclip::write(d, h, t, s.block(), clip, PasteMode::All));
    match res {
        Some(Ok((r0, c0, r1, c1))) => app.sel = Some(Sel { table: t, anchor: (r0, c0), cursor: (r1, c1) }),
        Some(Err(e)) => app.notify(format!("Couldn't paste every cell: {e}")),
        None => {}
    }
}

/// A table from the clipboard as a new table: inline at the caret in a document's body, else
/// on the page; its size, cells, column widths and row heights as copied (one undo step with
/// the insertion).
pub fn paste_new_table(app: &mut App, clip: &TableClip) {
    crate::insert::insert_object(app, pg_core::objects::NewObject::Table);
    let Some(t) = app.canvas.obj.filter(|o| app.table(*o).is_some()) else { return };
    let Some(w) = app.wb.as_mut() else { return };
    w.doc.begin_continue(&mut app.hist, "Insert Table");
    let res = tableclip::write_new(&mut w.doc, &mut app.hist, t, clip);
    w.doc.end(&mut app.hist);
    app.changed();
    app.refresh();
    if let Err(e) = res {
        app.notify(format!("Couldn't paste every cell: {e}"));
    }
}

pub fn clear_cells(app: &mut App, label: &str) {
    let Some(s) = app.sel else { return };
    let (r0, c0, r1, c1) = s.block();
    let t = s.table;
    app.edit(label, |d, h| {
        for r in r0..=r1 {
            for c in c0..=c1 {
                let _ = d.set_cell(h, t, r, c, &CellInput::Empty);
            }
        }
        d.recalc_formulas(h, t);
    });
}

pub fn paste_cells(app: &mut App, text: &str) {
    // a table copied in a suite app (or LibreOffice, a page): everything it holds
    if let Some(clip) = clipboard_table() {
        paste_table_cells(app, &clip);
        return;
    }
    let Some(s) = app.sel else { return };
    let t = s.table;
    let (r0, c0) = (s.block().0, s.block().1);
    let (rows, cols) = (table_rows(app, t), app.table(t).map_or(0, |(_, td)| td.cols));
    let text = text.to_string();
    app.edit("Paste", |d, h| {
        for (i, line) in text.lines().enumerate() {
            for (j, v) in line.split('\t').enumerate() {
                let (r, c) = (r0 + i as u32, c0 + j as u32);
                if r < rows && c < cols {
                    let _ = d.set_cell(h, t, r, c, &CellInput::parse(v));
                }
            }
        }
        // paragraphs copied with their formatting: one a row, bold and italic kept
        let rich = kn_ui::clipboard::rich(&text);
        if let Some(paras) = rich.as_deref().and_then(|p| pg_core::kn_model::richpaste::for_cells(p, &text)) {
            for (i, p) in paras.iter().enumerate() {
                if r0 + (i as u32) < rows {
                    d.format_cell(h, t, r0 + i as u32, c0, p);
                }
            }
        }
        d.recalc_formulas(h, t);
    });
}

fn move_sel(app: &mut App, dr: i32, dc: i32, extend: bool) {
    let Some(s) = app.sel else { return };
    let Some((_, t)) = app.table(s.table) else { return };
    let (rows, cols) = (table_rows(app, s.table) as i32, t.cols as i32);
    let (r, c) = s.cursor;
    let nr = (r as i32 + dr).clamp(0, rows - 1) as u32;
    let nc = (c as i32 + dc).clamp(0, cols - 1) as u32;
    app.sel = Some(if extend { Sel { cursor: (nr, nc), ..s } } else { Sel::cell(s.table, nr, nc) });
    with(|u| u.tab_start = None);
}

/// Tab / Shift-Tab: right / left, and from the last column to the next row at the column where
/// tabbing started (Keynote / Pages).
fn tab_move(app: &mut App, back: bool) {
    let Some(s) = app.sel else { return };
    let Some((_, t)) = app.table(s.table) else { return };
    let (rows, cols) = (table_rows(app, s.table), t.cols);
    let (r, c) = s.cursor;
    let start = with(|u| *u.tab_start.get_or_insert((s.table, r, c)));
    let (nr, nc) = if back {
        if c > 0 {
            (r, c - 1)
        } else if r > 0 {
            (r - 1, cols - 1)
        } else {
            (r, c)
        }
    } else if c + 1 < cols {
        (r, c + 1)
    } else if r + 1 < rows {
        (r + 1, if start.0 == s.table { start.2 } else { 0 })
    } else {
        (r, c)
    };
    app.sel = Some(Sel::cell(s.table, nr, nc));
}

/// Keys while cells are selected (and no cell is being edited).
/// Keys and text for the selected cells (`command`: Ctrl / Cmd held).
pub fn key_events(app: &mut App, ctx: &egui::Context, tab: Option<bool>, events: &[Event], command: bool) {
    let Some(s) = app.sel else { return };
    if editing() {
        return;
    }
    if let Some(shift) = tab {
        tab_move(app, shift);
        return;
    }
    for e in events.iter().cloned() {
        match e {
            Event::Text(t) if !t.is_empty() && !command => {
                // typing replaces the cell's content
                let (r, c) = s.cursor;
                app.sel = Some(Sel::cell(s.table, r, c));
                open_editor(app, s.table, r, c, Some(t));
                return;
            }
            Event::Key { key, pressed: true, modifiers, .. } => match key {
                Key::Enter => {
                    let (r, c) = s.cursor;
                    open_editor(app, s.table, r, c, None);
                    return;
                }
                Key::Escape => app.sel = None,
                Key::Backspace | Key::Delete => clear_cells(app, "Delete"),
                Key::ArrowUp => move_sel(app, -1, 0, modifiers.shift),
                Key::ArrowDown => move_sel(app, 1, 0, modifiers.shift),
                Key::ArrowLeft => move_sel(app, 0, -1, modifiers.shift),
                Key::ArrowRight => move_sel(app, 0, 1, modifiers.shift),
                _ => {}
            },
            Event::Copy => {
                put_cells(app, ctx);
            }
            Event::Cut => {
                if put_cells(app, ctx) {
                    clear_cells(app, "Cut");
                }
            }
            Event::Paste(text) => paste_cells(app, &text),
            _ => {}
        }
    }
}

/// Letters of a column (0 -> "A", 26 -> "AA").
fn column_letters(c: u32) -> String {
    let mut s = String::new();
    let mut n = c + 1;
    while n > 0 {
        s.insert(0, char::from(b'A' + ((n - 1) % 26) as u8));
        n = (n - 1) / 26;
    }
    s
}

/// Where a selected table sits on screen.
struct View {
    id: ObjId,
    page: usize,
    /// Screen point of the table's top-left.
    origin: Pos2,
    zoom: f32,
    t: TableData,
    locked: bool,
    /// The table's own row of each row shown here (a table continued over pages: this page's
    /// part); empty when the whole table is shown.
    rows: Vec<u32>,
}

impl View {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.zoom
    }
    fn size(&self) -> (f32, f32) {
        (self.t.col_widths.iter().sum(), self.t.row_heights.iter().sum())
    }
    /// A shown row's own row in the table.
    fn model_row(&self, local: u32) -> u32 {
        self.rows.get(local as usize).copied().unwrap_or(local)
    }
    /// Where the table's row `r` is shown here (None: on another page's part).
    fn local_row(&self, r: u32) -> Option<u32> {
        if self.rows.is_empty() {
            return (r < self.t.rows).then_some(r);
        }
        self.rows.iter().position(|m| *m == r).map(|i| i as u32)
    }
    /// Table rows r0..=r1 as this part's rows (clipped to the rows shown here).
    fn local_span(&self, r0: u32, r1: u32) -> Option<(u32, u32)> {
        if self.rows.is_empty() {
            return Some((r0, r1));
        }
        let a = self.rows.iter().position(|m| *m >= r0)?;
        let b = self.rows.iter().rposition(|m| *m <= r1)?;
        (a <= b).then_some((a as u32, b as u32))
    }
    fn block(&self, r0: u32, c0: u32, r1: u32, c1: u32) -> Rect {
        let Some((r0, r1)) = self.local_span(r0, r1) else { return Rect::NOTHING };
        let (x0, y0, _, _) = cell_box(&self.t, r0, c0);
        let (x1, y1, w1, h1) = cell_box(&self.t, r1, c1);
        Rect::from_two_pos(self.at(x0, y0), self.at(x1 + w1, y1 + h1))
    }
    /// The table point under a screen point.
    fn local(&self, q: Pos2) -> egui::Vec2 {
        (q - self.origin) / self.zoom
    }
}

fn view(app: &App, id: ObjId) -> Option<View> {
    let l = app.layout.as_ref()?;
    // a table continued over pages: the part holding the cell being edited or the selection's
    // cursor (else the one last clicked, else the first)
    let editing = with(|u| u.cell.as_ref().filter(|c| c.0 == id).map(|c| c.1));
    let focus = editing.or(app.sel.filter(|s| s.table == id).map(|s| s.cursor.0));
    let parts: Vec<(usize, &Drawable, &TableData)> = app
        .drawables
        .iter()
        .zip(&app.drawable_page)
        .filter(|(d, _)| d.id == id)
        .filter_map(|(d, pg)| match &d.kind {
            DrawableKind::Table(t) => Some((*pg, d, t)),
            _ => None,
        })
        .collect();
    // (a row split over two pages is in both parts: the half last clicked, else the first)
    let holds = |t: &TableData, r: u32| t.row_map.is_empty() || t.row_map.contains(&r);
    // (a split cell being edited: on the half where its text starts, the rest drawn on the next)
    let (page, d, t) = editing
        .and_then(|r| parts.iter().find(|(_, _, t)| holds(t, r)))
        .or_else(|| focus.and_then(|r| parts.iter().find(|(pg, _, t)| Some(*pg) == app.table_page && holds(t, r)).or_else(|| parts.iter().find(|(_, _, t)| holds(t, r)))))
        .or_else(|| parts.iter().find(|(pg, _, _)| Some(*pg) == app.table_page))
        .or(parts.first())
        .copied()?;
    if d.geom.angle.rem_euclid(360.0) != 0.0 {
        return None;
    }
    Some(View { id, page, origin: app.canvas.page_to_screen(l, page, egui::pos2(d.geom.x, d.geom.y)), zoom: app.canvas.zoom, t: t.clone(), locked: d.locked, rows: t.row_map.clone() })
}

/// The table's parts on other pages than `page` (a table continued over pages), as views.
fn other_views(app: &App, id: ObjId, page: usize) -> Vec<View> {
    let Some(l) = app.layout.as_ref() else { return Vec::new() };
    app.drawables
        .iter()
        .zip(&app.drawable_page)
        .filter(|(d, pg)| d.id == id && **pg != page && d.geom.angle.rem_euclid(360.0) == 0.0)
        .filter_map(|(d, pg)| match &d.kind {
            DrawableKind::Table(t) => Some(View { id, page: *pg, origin: app.canvas.page_to_screen(l, *pg, egui::pos2(d.geom.x, d.geom.y)), zoom: app.canvas.zoom, t: t.clone(), locked: d.locked, rows: t.row_map.clone() }),
            _ => None,
        })
        .collect()
}

/// The selected table's chrome, cell selection and cell editor (after the pages are drawn,
/// before the canvas takes the pointer). True while the pointer is the table's: the canvas
/// leaves the press alone then.
pub fn ui(app: &mut App, ui: &mut egui::Ui) -> bool {
    let table = match app.selected_objs()[..] {
        [id] if app.table(id).is_some() && app.canvas.editing.is_none() => Some(id),
        _ => None,
    };
    let Some(id) = table else {
        commit(app);
        with(|u| {
            u.tab_menu = None;
            u.add_stepper = None;
            u.tab_drag = None;
            u.border_drag = None;
            u.fill_drag = None;
            u.cell_drag = None;
        });
        return false;
    };
    if app.sel.is_some_and(|s| s.table != id) {
        app.sel = None;
    }
    if with(|u| u.cell.as_ref().is_some_and(|c| c.0 != id)) {
        commit(app);
    }
    if app.canvas.dragging() {
        return false;
    }
    let Some(v) = view(app, id) else { return false };
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut hot = Vec::new();
    // cells being selected by dragging
    if with(|u| u.cell_drag) == Some(id) {
        if ui.input(|i| i.pointer.primary_down()) {
            if let (Some(q), Some(s)) = (pointer, app.sel) {
                let lp = v.local(q);
                if let (Some(c), Some(r)) = (index_at(&v.t.col_widths, lp.x, true), index_at(&v.t.row_heights, lp.y, true)) {
                    app.sel = Some(Sel { cursor: (v.model_row(r), c), ..s });
                }
            }
            ui.ctx().request_repaint();
        } else {
            with(|u| u.cell_drag = None);
        }
    }
    if !editing() {
        cell_selection(app, ui, &v, &mut hot);
        borders(app, ui, &v, &mut hot);
    }
    // the selected cells' share on the table's other pages (a row split over two pages: both
    // halves are the one cell, also while it's being edited)
    {
        let edited = with(|u| u.cell.as_ref().filter(|c| c.0 == id).map(|c| Sel::cell(id, c.1, c.2)));
        if let Some(s) = edited.or(app.sel.filter(|s| s.table == id)) {
            let (r0, c0, r1, c1) = app.with_merges(id, s.block());
            let blue = theme::ACCENT();
            for ov in other_views(app, id, v.page) {
                let r = ov.block(r0, c0, r1, c1);
                if r.is_positive() {
                    ui.painter().rect_filled(r, 0.0, blue.gamma_multiply(0.10));
                    ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, blue), StrokeKind::Middle);
                }
            }
        }
    }
    chrome(app, ui, &v, &mut hot);
    if let Some(r) = cell_editor(app, ui, &v) {
        hot.push(r);
    }
    if let Some(r) = with(|u| u.edit_cont) {
        hot.push(r);
    }
    let busy = with(|u| u.tab_drag.is_some() || u.border_drag.is_some() || u.fill_drag.is_some());
    busy || pointer.is_some_and(|q| hot.iter().any(|r| r.contains(q)))
}

// ------------------------------------------------------------------ for other front ends (ffi.rs)

/// The selected table as the canvas's table chrome needs it (page points): its place, rows and
/// columns, the cells selected, the cell being edited and that cell's look.
pub fn api_state(app: &App) -> serde_json::Value {
    use serde_json::json;
    let id = match app.selected_objs()[..] {
        [id] if app.table(id).is_some() && app.canvas.editing.is_none() => id,
        _ => return serde_json::Value::Null,
    };
    let Some((d, t)) = app.table(id) else { return serde_json::Value::Null };
    if d.geom.angle.rem_euclid(360.0) != 0.0 {
        return serde_json::Value::Null;
    }
    let sel = app.sel.filter(|s| s.table == id).map(|s| {
        let (r0, c0, r1, c1) = app.with_merges(id, s.block());
        json!([r0, c0, r1, c1])
    });
    let editing = with(|u| u.cell.clone()).filter(|c| c.0 == id).map(|(_, r, c, text, _)| {
        let style = t.cell_styles.get((r * t.cols + c) as usize).cloned().unwrap_or_default();
        let col = |k: pg_core::kn_model::Color| json!([k.r, k.g, k.b, k.a]);
        let fill = match &style.fill {
            pg_core::kn_model::Fill::Color(k) if k.a > 0.99 => Some(col(*k)),
            pg_core::kn_model::Fill::Gradient { stops, .. } if !stops.is_empty() => Some(col(stops[0].1)),
            _ => None,
        };
        let align = match style.align {
            pg_core::kn_model::Align::Center => "center",
            pg_core::kn_model::Align::Right => "right",
            pg_core::kn_model::Align::Natural if text.trim().parse::<f64>().is_ok() => "right",
            _ => "left",
        };
        json!({
            "r": r, "c": c, "text": text,
            "size": if style.text.size > 0.0 { style.text.size } else { 11.0 },
            "color": (style.text.color.a > 0.0).then(|| col(style.text.color)),
            "fill": fill, "align": align, "padding": style.padding,
            "valign": format!("{:?}", style.valign),
        })
    });
    let empty = |k: u32, rows: bool| {
        let cell = |r: u32, c: u32| t.cells.get((r * t.cols + c) as usize).is_none_or(|x| x.trim().is_empty());
        if rows { (0..t.cols).all(|c| cell(k, c)) } else { (0..t.rows).all(|r| cell(r, k)) }
    };
    let floor = |rows: bool, cur: u32| (1..cur).rev().take_while(|&k| empty(k, rows)).last().unwrap_or(cur).max(1);
    json!({
        "id": id,
        "page": app.obj_page.get(&id).copied().unwrap_or(0),
        "x": d.geom.x, "y": d.geom.y,
        "colWidths": t.col_widths, "rowHeights": t.row_heights,
        "rows": t.rows, "cols": t.cols,
        "headerRows": t.header_rows, "footerRows": t.footer_rows,
        "locked": d.locked,
        "sel": sel,
        "anchor": app.sel.filter(|s| s.table == id).map(|s| json!([s.anchor.0, s.anchor.1])),
        "editing": editing,
        "rowFloor": floor(true, t.rows), "colFloor": floor(false, t.cols),
    })
}

/// A row / column tab's menu (tab_menu) as menu data.
pub fn tab_menu_items(app: &App, rows: bool, i: u32) -> Vec<crate::menus::MItem> {
    use crate::menus::MItem;
    let item = |label: &str, cmd: &str| MItem::Cmd { label: label.into(), action: format!("cmd:{cmd}"), enabled: crate::menus::enabled(app, cmd), bold: false, checked: false };
    let mut v = Vec::new();
    if rows {
        v.extend([item("Add Row Above", "Table > Add Row Above"), item("Add Row Below", "Table > Add Row Below"), MItem::Sep, item("Delete Row", "Table > Delete Row")]);
    } else {
        v.extend([item("Sort Ascending", "Table > Sort Ascending"), item("Sort Descending", "Table > Sort Descending"), MItem::Sep, item("Add Column Before", "Table > Add Column Before"), item("Add Column After", "Table > Add Column After"), MItem::Sep, item("Delete Column", "Table > Delete Column")]);
    }
    v.push(MItem::Sep);
    v.push(MItem::act(if rows { "Fit Height to Content" } else { "Fit Width to Content" }, format!("tbl:fit:{}:{i}", u8::from(rows))));
    v.push(MItem::Sep);
    v.extend([item("Cut", "Cut"), item("Copy", "Copy"), item("Paste", "Paste")]);
    v.push(MItem::act("Clear All", "tbl:clear"));
    v
}

/// A table chrome action: "select:r0:c0:r1:c1", "all", "edit:r:c", "text:<text>", "commit",
/// "commitTab:<0|1 back>", "cancel", "size:<rows 0|1>:i:pt", "count:<rows>:n", "move:lo:hi:before",
/// "autofill:r1:c1", "fit:<rows>:i", "clear", "moveStart" (the table follows the pointer).
pub fn api_action(app: &mut App, a: &str) {
    let Some(id) = app.selected_objs().first().copied().filter(|id| app.table(*id).is_some()) else { return };
    let parts: Vec<&str> = a.splitn(2, ':').collect();
    let (kind, rest) = (parts[0], parts.get(1).copied().unwrap_or(""));
    let nums: Vec<u32> = rest.split(':').filter_map(|x| x.parse().ok()).collect();
    let n = |i: usize| nums.get(i).copied().unwrap_or(0);
    match kind {
        "select" => {
            commit(app);
            select_range(app, id, (n(0), n(1)), (n(2), n(3)));
        }
        "all" => {
            commit(app);
            app.sel = None;
        }
        "edit" => {
            commit(app);
            app.sel = Some(Sel::cell(id, n(0), n(1)));
            open_editor(app, id, n(0), n(1), None);
        }
        "type" => {
            // typing on selected cells replaces the cursor cell's content
            if let Some(s) = app.sel {
                let (r, c) = s.cursor;
                app.sel = Some(Sel::cell(id, r, c));
                open_editor(app, id, r, c, Some(rest.to_string()));
            }
        }
        "text" => with(|u| {
            if let Some(c) = u.cell.as_mut() {
                c.3 = rest.to_string();
            }
        }),
        "commit" | "commitTab" => {
            let cell = with(|u| u.cell.as_ref().map(|c| (c.1, c.2)));
            commit(app);
            if let Some((r, c)) = cell {
                app.sel = Some(Sel::cell(id, r, c));
                if kind == "commitTab" {
                    tab_move(app, rest == "1");
                }
            }
        }
        "cancel" => {
            with(|u| u.cell = None);
            if let Some(orig) = with(|u| u.edit_orig.take()) {
                let s = app.sel;
                if let Some(s) = s {
                    let (r, c) = s.cursor;
                    let rich = rich_storage(app, id, r, c);
                    app.edit("Typing", |d, h| {
                        let r2 = write_typed(d, h, rich, id, r, c, &orig);
                        d.recalc_formulas(h, id);
                        r2
                    });
                    app.flow_cache.forget_pieces();
                }
            }
        }
        "size" => {
            let rows = n(0) == 1;
            let size: f32 = rest.split(':').nth(2).and_then(|x| x.parse().ok()).unwrap_or(30.0);
            let i = n(1);
            app.edit(if rows { "Resize Row" } else { "Resize Column" }, |d, h| d.set_table_sizes(h, id, rows, &[(i, size.max(if rows { 12.0 } else { 20.0 }))]));
        }
        "count" => {
            let rows = n(0) == 1;
            let cur = app.table(id).map(|(_, t)| if rows { t.rows } else { t.cols }).unwrap_or(1);
            set_count(app, id, rows, cur, n(1).clamp(1, 255));
        }
        "move" => {
            let (lo, hi, before) = (n(0), n(1), n(2));
            let cols = app.table(id).map(|(_, t)| t.cols).unwrap_or(1);
            match app.edit(if hi > lo { "Move Rows" } else { "Move Row" }, |d, h| d.move_table_rows(h, id, lo, hi, before)) {
                Some(Ok(at)) => select_range(app, id, (at, 0), (at + hi - lo, cols - 1)),
                Some(Err(e)) => app.notify(e.to_string()),
                None => {}
            }
        }
        "autofill" => {
            if let Some(s) = app.sel {
                let (r0, c0, r1, c1) = app.with_merges(id, s.block());
                let (to_r1, to_c1) = (n(0).max(r1), n(1).max(c1));
                if (to_r1, to_c1) != (r1, c1) {
                    if let Some(Err(e)) = app.edit("Autofill", |d, h| d.autofill(h, id, (r0, c0, r1, c1), (r0, c0, to_r1, to_c1))) {
                        app.notify(e.to_string());
                    }
                    app.sel = Some(Sel { table: id, anchor: (r0, c0), cursor: (to_r1, to_c1) });
                }
            }
        }
        "fit" => {
            let (rows, i) = (n(0) == 1, n(1));
            app.edit(if rows { "Fit Height to Content" } else { "Fit Width to Content" }, |d, h| d.fit_table_to_content(h, id, rows, &[i]));
        }
        "clear" => clear_cells(app, "Clear All"),
        // the corner button dragged: the table moves with the pointer (view point x, y)
        "moveStart" => {
            commit(app);
            app.sel = None;
            let page = app.obj_page.get(&id).copied().unwrap_or(0);
            let xy: Vec<f32> = rest.split(':').filter_map(|v| v.parse().ok()).collect();
            if xy.len() == 2 && !app.drawables.iter().any(|d| d.id == id && d.locked) {
                crate::canvas::start_move(app, id, page, egui::pos2(xy[0], xy[1]));
            }
        }
        _ => {}
    }
}

const BAR: f32 = 20.0;
const GAP: f32 = 6.0;
const BTN: f32 = 24.0;

/// The row / column tabs, the corner button and the add buttons (Keydeck's, R32).
fn chrome(app: &mut App, ui: &mut egui::Ui, v: &View, hot: &mut Vec<Rect>) {
    let id = v.id;
    let t = &v.t;
    let (w, h) = v.size();
    let (tl, br) = (v.at(0.0, 0.0), v.at(w, h));
    let col_bar = Rect::from_min_max(egui::pos2(tl.x, tl.y - GAP - BAR), egui::pos2(br.x, tl.y - GAP));
    let row_bar = Rect::from_min_max(egui::pos2(tl.x - GAP - BAR, tl.y), egui::pos2(tl.x - GAP, br.y));
    hot.push(col_bar);
    // the row bar and its chevrons just right of it
    hot.push(Rect::from_min_max(row_bar.min, egui::pos2(row_bar.max.x + 18.0, row_bar.max.y)));
    let sel = app.sel.filter(|s| s.table == id).map(|s| s.block());
    let whole_rows = sel.is_some_and(|(_, c0, _, c1)| c0 == 0 && c1 + 1 >= t.cols && t.cols > 1);
    let whole_cols = sel.is_some_and(|(r0, _, r1, _)| r0 == 0 && r1 + 1 >= t.rows && t.rows > 1);
    let bar_fill = theme::tint(Color32::from_gray(0xf4));
    let bar_line = theme::tint(Color32::from_gray(0xc8));
    let label = theme::tint(Color32::from_gray(0x70));
    let tint = Color32::from_rgb(0xcf, 0xe0, 0xfb);
    let blue = theme::ACCENT();
    let p = ui.painter().clone();
    p.rect(col_bar, 4.0, bar_fill, Stroke::new(1.0, bar_line), StrokeKind::Inside);
    p.rect(row_bar, 4.0, bar_fill, Stroke::new(1.0, bar_line), StrokeKind::Inside);
    let font = egui::FontId::proportional(11.5);
    let mut menu_req: Option<(bool, u32, Pos2)> = None;
    let mut select: Option<(bool, u32, bool)> = None;
    let (mut col_tabs, mut row_tabs): (Vec<Rect>, Vec<Rect>) = (Vec::new(), Vec::new());
    let mut x = 0.0;
    for (c, cw) in t.col_widths.iter().enumerate() {
        let c = c as u32;
        let r = Rect::from_min_max(egui::pos2(v.at(x, 0.0).x, col_bar.min.y), egui::pos2(v.at(x + cw, 0.0).x, col_bar.max.y));
        x += cw;
        let covered = sel.is_some_and(|(_, c0, _, c1)| (c0..=c1).contains(&c));
        let solid = covered && whole_cols;
        col_tabs.push(r);
        let resp = ui.interact(r, ui.scope_id().with(("col-tab", id, c)), Sense::click_and_drag());
        if resp.drag_started() {
            with(|u| u.tab_drag = Some((id, false, c, c, false)));
        }
        let fill = if solid { blue } else if covered { tint } else if resp.hovered() { Color32::WHITE } else { Color32::TRANSPARENT };
        if fill != Color32::TRANSPARENT {
            p.rect_filled(r.shrink(1.0), 3.0, fill);
        }
        if c > 0 {
            p.vline(r.min.x, r.y_range().shrink(3.0), Stroke::new(1.0, bar_line));
        }
        theme::centered(&p, r.center(), column_letters(c), font.clone(), if solid { Color32::WHITE } else { label });
        let chevron = Rect::from_min_max(egui::pos2(r.max.x - 20.0, r.min.y), r.max);
        if resp.hovered() {
            kn_ui::icons::draw(&p, Rect::from_center_size(chevron.center(), vec2(11.0, 11.0)), kn_ui::icons::Icon::ChevronDown, theme::tint(Color32::from_gray(0x60)));
        }
        let on_chevron = resp.interact_pointer_pos().is_some_and(|q| chevron.contains(q));
        if resp.secondary_clicked() || (resp.clicked() && on_chevron) {
            menu_req = Some((false, c, egui::pos2(r.min.x, r.max.y + 2.0)));
        } else if resp.clicked() {
            select = Some((false, c, ui.input(|i| i.modifiers.shift)));
        }
    }
    let mut y = 0.0;
    for (rr, rh) in t.row_heights.iter().enumerate() {
        let ri = rr as u32;
        // (the table's own row: a table continued over pages numbers on from the page before)
        let mr = v.model_row(ri);
        let r = Rect::from_min_max(egui::pos2(row_bar.min.x, v.at(0.0, y).y), egui::pos2(row_bar.max.x, v.at(0.0, y + rh).y));
        y += rh;
        let covered = sel.is_some_and(|(r0, _, r1, _)| (r0..=r1).contains(&mr));
        let solid = covered && whole_rows;
        row_tabs.push(r);
        let resp = ui.interact(r, ui.scope_id().with(("row-tab", id, ri)), Sense::click_and_drag());
        if resp.drag_started() {
            // a selected row's tab moves the selected rows; any other tab selects across
            with(|u| {
                u.tab_drag = Some(match sel {
                    Some((r0, _, r1, _)) if solid => (id, true, r0, r1, true),
                    _ => (id, true, ri, ri, false),
                })
            });
        }
        let fill = if solid { blue } else if covered { tint } else if resp.hovered() { Color32::WHITE } else { Color32::TRANSPARENT };
        if fill != Color32::TRANSPARENT {
            p.rect_filled(r.shrink(1.0), 3.0, fill);
        }
        if ri > 0 {
            p.hline(r.x_range().shrink(3.0), r.min.y, Stroke::new(1.0, bar_line));
        }
        theme::centered(&p, r.center(), format!("{}", mr + 1), font.clone(), if solid { Color32::WHITE } else { label });
        let chev = Rect::from_center_size(egui::pos2(r.max.x + 10.0, r.center().y), vec2(16.0, r.height().min(22.0)));
        let cresp = ui.interact(chev, ui.scope_id().with(("row-chev", id, ri)), Sense::click());
        if resp.hovered() || cresp.hovered() {
            p.rect_filled(chev, 3.0, Color32::WHITE);
            kn_ui::icons::draw(&p, Rect::from_center_size(chev.center(), vec2(11.0, 11.0)), kn_ui::icons::Icon::ChevronDown, theme::tint(Color32::from_gray(0x60)));
        }
        if resp.secondary_clicked() || cresp.clicked() {
            menu_req = Some((true, mr, egui::pos2(r.max.x + 2.0, r.min.y)));
        } else if resp.clicked() {
            select = Some((true, mr, ui.input(|i| i.modifiers.shift)));
        }
    }
    // the lines between tabs: drag one to resize the row / column before it
    for (rows, tabs) in [(false, &col_tabs), (true, &row_tabs)] {
        for (i, r) in tabs.iter().enumerate() {
            let zone = if rows { Rect::from_x_y_ranges(r.x_range(), (r.max.y - 4.0)..=(r.max.y + 4.0)) } else { Rect::from_x_y_ranges((r.max.x - 4.0)..=(r.max.x + 4.0), r.y_range()) };
            let resp = ui.interact(zone, ui.scope_id().with(("tab-line", id, rows, i)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(if rows { egui::CursorIcon::ResizeRow } else { egui::CursorIcon::ResizeColumn });
            }
            if resp.drag_started() {
                let size = if rows { t.row_heights[i] } else { t.col_widths[i] };
                if let Some(q) = ui.input(|inp| inp.pointer.press_origin()) {
                    with(|u| u.border_drag = Some((id, rows, i as u32, size, q)));
                }
            }
        }
    }
    // a drag that began on a tab: select across tabs, or move the selected rows
    if let Some((tid, rows, lo, hi, moving)) = with(|u| u.tab_drag).filter(|d| d.0 == id) {
        let tabs = if rows { &row_tabs } else { &col_tabs };
        let q = ui.input(|i| i.pointer.latest_pos());
        let along = |q: Pos2| if rows { q.y } else { q.x };
        if let (Some(q), false) = (q, tabs.is_empty()) {
            let vv = along(q);
            let under = tabs.iter().position(|r| vv < if rows { r.max.y } else { r.max.x }).unwrap_or(tabs.len() - 1) as u32;
            if moving {
                let (first, end) = (t.header_rows, t.rows.saturating_sub(t.footer_rows));
                let edges: Vec<f32> = std::iter::once(tabs[0].min.y).chain(tabs.iter().map(|r| r.max.y)).collect();
                let before = (first..=end).min_by(|a, b| (edges[*a as usize] - vv).abs().total_cmp(&(edges[*b as usize] - vv).abs())).unwrap_or(first);
                p.hline(row_bar.min.x..=br.x, edges[before as usize], Stroke::new(3.0, blue));
                let carried = Rect::from_min_max(egui::pos2(row_bar.min.x, tabs[lo as usize].min.y), egui::pos2(br.x, tabs[hi as usize].max.y));
                p.rect_filled(carried.translate(vec2(0.0, vv - carried.center().y)), 2.0, blue.gamma_multiply(0.18));
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if ui.input(|i| i.pointer.any_released()) {
                    with(|u| u.tab_drag = None);
                    if !(lo..=hi + 1).contains(&before) {
                        match app.edit(if hi > lo { "Move Rows" } else { "Move Row" }, |d, h| d.move_table_rows(h, tid, lo, hi, before)) {
                            Some(Ok(at)) => select_range(app, tid, (at, 0), (at + hi - lo, t.cols - 1)),
                            Some(Err(e)) => app.notify(e.to_string()),
                            None => {}
                        }
                    }
                }
            } else {
                let (a, b) = (lo.min(under), lo.max(under));
                if rows {
                    select_range(app, tid, (a, 0), (b, t.cols - 1));
                } else {
                    select_range(app, tid, (0, a), (t.rows - 1, b));
                }
                if ui.input(|i| i.pointer.any_released()) {
                    with(|u| u.tab_drag = None);
                }
            }
            ui.ctx().request_repaint();
        }
        if !ui.input(|i| i.pointer.any_down()) {
            with(|u| u.tab_drag = None);
        }
    }
    if let Some((rows, i, shift)) = select {
        commit(app);
        let anchor = app.sel.filter(|s| s.table == id && shift).map(|s| if rows { s.anchor.0 } else { s.anchor.1 }).unwrap_or(i);
        let (a, b) = (anchor.min(i), anchor.max(i));
        if rows {
            select_range(app, id, (a, 0), (b, t.cols - 1));
        } else {
            select_range(app, id, (0, a), (t.rows - 1, b));
        }
    }
    if let Some((rows, i, pos)) = menu_req {
        commit(app);
        if rows {
            select_range(app, id, (i, 0), (i, t.cols - 1));
        } else {
            select_range(app, id, (0, i), (t.rows - 1, i));
        }
        let pass = ui.ctx().cumulative_pass_nr();
        with(|u| {
            u.tab_menu = Some((id, rows, i, pos));
            u.popup_opened = pass;
        });
    }
    // corner button: the whole table (click) / move it (drag); "||" and "=": add columns / rows
    let round = |p: &egui::Painter, c: Pos2, hover: bool, glyph: &str| {
        p.circle(c, BTN / 2.0, if hover { blue } else { Color32::WHITE }, Stroke::new(1.0, if hover { blue } else { bar_line }));
        let ink = Stroke::new(1.6, if hover { Color32::WHITE } else { label });
        match glyph {
            "o" => {
                p.circle_stroke(c, 4.8, ink);
            }
            "||" => {
                p.vline(c.x - 2.3, (c.y - 5.0)..=(c.y + 5.0), ink);
                p.vline(c.x + 2.3, (c.y - 5.0)..=(c.y + 5.0), ink);
            }
            _ => {
                p.hline((c.x - 5.0)..=(c.x + 5.0), c.y - 2.3, ink);
                p.hline((c.x - 5.0)..=(c.x + 5.0), c.y + 2.3, ink);
            }
        }
    };
    let corner = egui::pos2(row_bar.center().x, col_bar.center().y);
    let corner_r = Rect::from_center_size(corner, vec2(BTN, BTN));
    hot.push(corner_r);
    let rc = ui.interact(corner_r, ui.scope_id().with(("tbl-all", id)), Sense::click_and_drag());
    round(&p, corner, rc.hovered() || rc.dragged(), "o");
    if rc.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if rc.clicked() {
        commit(app);
        app.sel = None;
    }
    if rc.drag_started() && !v.locked {
        commit(app);
        app.sel = None;
        if let Some(q) = ui.input(|i| i.pointer.press_origin()) {
            crate::canvas::start_move(app, id, v.page, q);
        }
    }
    for (rows, c, glyph) in [(false, egui::pos2(col_bar.max.x + GAP + BTN / 2.0, col_bar.center().y), "||"), (true, egui::pos2(row_bar.center().x, row_bar.max.y + GAP + BTN / 2.0), "=")] {
        let btn = Rect::from_center_size(c, vec2(BTN, BTN));
        hot.push(btn);
        let resp = ui.interact(btn, ui.scope_id().with(("tbl-add", id, rows)), Sense::click_and_drag());
        round(&p, c, resp.hovered() || resp.dragged(), glyph);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if rows { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal });
        }
        if resp.clicked() {
            let pass = ui.ctx().cumulative_pass_nr();
            with(|u| {
                u.add_stepper = if u.add_stepper.is_some_and(|s| s.0 == id && s.1 == rows) { None } else { Some((id, rows, c + vec2(BTN, 0.0))) };
                u.popup_opened = pass;
            });
        }
        let (cur, last) = if rows { (t.rows, t.row_heights.last().copied().unwrap_or(30.0)) } else { (t.cols, t.col_widths.last().copied().unwrap_or(80.0)) };
        let step = (last * v.zoom).max(8.0);
        // dragging back only takes away empty rows / columns at the end
        let empty = |k: u32| {
            let cell = |r: u32, c: u32| t.cells.get((r * t.cols + c) as usize).is_none_or(|x| x.trim().is_empty());
            if rows { (0..t.cols).all(|c| cell(k, c)) } else { (0..t.rows).all(|r| cell(r, k)) }
        };
        let floor = (1..cur).rev().take_while(|&k| empty(k)).last().unwrap_or(cur).max(1);
        let origin_id = ui.scope_id().with(("tbl-add-origin", id, rows));
        if resp.drag_started() {
            if let Some(o) = ui.input(|i| i.pointer.press_origin()) {
                ui.data_mut(|d| d.insert_temp(origin_id, o));
            }
        }
        let origin: Option<Pos2> = ui.data(|d| d.get_temp(origin_id));
        let target = |q: Pos2| {
            let d = origin.map(|o| if rows { q.y - o.y } else { q.x - o.x }).unwrap_or(0.0);
            (cur as f32 + (d / step).round()).clamp(floor as f32, 255.0) as u32
        };
        if resp.dragged() {
            if let Some(q) = resp.interact_pointer_pos() {
                let n = target(q);
                let edge = if rows { br.y + (n as f32 - cur as f32) * step } else { br.x + (n as f32 - cur as f32) * step };
                let line = if rows { [egui::pos2(tl.x, edge), egui::pos2(br.x, edge)] } else { [egui::pos2(edge, tl.y), egui::pos2(edge, br.y)] };
                p.line_segment(line, Stroke::new(2.0, blue));
                let what = if rows { if n == 1 { "row" } else { "rows" } } else if n == 1 { "column" } else { "columns" };
                tip(&p, q, format!("{n} {what}"));
            }
            ui.ctx().request_repaint();
        }
        if resp.drag_stopped() {
            if let Some(q) = resp.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos())) {
                let n = target(q);
                if n != cur {
                    set_count(app, id, rows, cur, n);
                }
            }
        }
    }
    tab_menu(app, ui, hot);
    add_stepper(app, ui, t.rows, t.cols, hot);
}

fn tip(p: &egui::Painter, q: Pos2, text: String) {
    let g = p.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::WHITE);
    let at = q + vec2(14.0, 14.0);
    p.rect_filled(Rect::from_min_size(at, g.size() + vec2(12.0, 6.0)), 4.0, Color32::from_black_alpha(200));
    p.galley(at + vec2(6.0, 3.0), g, Color32::WHITE);
}

/// A row / column tab's menu (rows have no Sort items, as in Pages / Keynote).
fn tab_menu(app: &mut App, ui: &mut egui::Ui, hot: &mut Vec<Rect>) {
    let Some((id, is_row, i, pos)) = with(|u| u.tab_menu) else { return };
    let mut close = false;
    let r = egui::Area::new(ui.scope_id().with(("tab-menu", id))).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
        egui::Frame::menu(ui.style()).show(ui, |ui| {
            ui.set_min_width(210.0);
            ui.style_mut().visuals.button_frame = false;
            ui.style_mut().spacing.button_padding = vec2(8.0, 3.0);
            let item = |ui: &mut egui::Ui, app: &mut App, label: &str, cmd: &str| -> bool {
                let on = crate::menus::enabled(app, cmd);
                let clicked = ui.add_enabled(on, egui::Button::new(label).min_size(vec2(210.0, 0.0))).clicked();
                if clicked {
                    let ctx = ui.ctx().clone();
                    crate::menus::run(app, &ctx, cmd);
                }
                clicked
            };
            if is_row {
                close |= item(ui, app, "Add Row Above", "Table > Add Row Above");
                close |= item(ui, app, "Add Row Below", "Table > Add Row Below");
                ui.separator();
                close |= item(ui, app, "Delete Row", "Table > Delete Row");
            } else {
                close |= item(ui, app, "Sort Ascending", "Table > Sort Ascending");
                close |= item(ui, app, "Sort Descending", "Table > Sort Descending");
                ui.separator();
                close |= item(ui, app, "Add Column Before", "Table > Add Column Before");
                close |= item(ui, app, "Add Column After", "Table > Add Column After");
                ui.separator();
                close |= item(ui, app, "Delete Column", "Table > Delete Column");
            }
            ui.separator();
            let fit = if is_row { "Fit Height to Content" } else { "Fit Width to Content" };
            if ui.add(egui::Button::new(fit).min_size(vec2(210.0, 0.0))).clicked() {
                app.edit(fit, |d, h| d.fit_table_to_content(h, id, is_row, &[i]));
                close = true;
            }
            ui.separator();
            for l in ["Cut", "Copy", "Paste"] {
                close |= item(ui, app, l, l);
            }
            if ui.add(egui::Button::new("Clear All").min_size(vec2(210.0, 0.0))).clicked() {
                clear_cells(app, "Clear All");
                close = true;
            }
        });
    });
    hot.push(r.response.rect);
    let just_opened = ui.ctx().cumulative_pass_nr() <= with(|u| u.popup_opened) + 1;
    if close || (r.response.clicked_elsewhere() && !just_opened) || ui.input(|i| i.key_pressed(Key::Escape)) {
        with(|u| u.tab_menu = None);
    }
}

/// The add-rows / add-columns count stepper.
fn add_stepper(app: &mut App, ui: &mut egui::Ui, rows: u32, cols: u32, hot: &mut Vec<Rect>) {
    let Some((id, is_rows, pos)) = with(|u| u.add_stepper) else { return };
    let cur = if is_rows { rows } else { cols };
    let mut want = cur;
    let r = egui::Area::new(ui.scope_id().with(("add-stepper", id))).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
        egui::Frame::menu(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(if is_rows { "Rows" } else { "Columns" });
                ui.add(egui::DragValue::new(&mut want).range(1..=255));
                if ui.small_button("▲").clicked() {
                    want = cur + 1;
                }
                if ui.small_button("▼").clicked() && cur > 1 {
                    want = cur - 1;
                }
            });
        });
    });
    hot.push(r.response.rect);
    if want != cur {
        set_count(app, id, is_rows, cur, want);
    }
    let just_opened = ui.ctx().cumulative_pass_nr() <= with(|u| u.popup_opened) + 1;
    if (r.response.clicked_elsewhere() && !just_opened) || ui.input(|i| i.key_pressed(Key::Escape)) {
        with(|u| u.add_stepper = None);
    }
}

/// Give a table `want` rows / columns (from `cur`): new ones copy the last one's size, and the
/// last ones go first.
fn set_count(app: &mut App, id: ObjId, is_rows: bool, cur: u32, want: u32) {
    commit(app);
    let axis = if is_rows { Axis::Row } else { Axis::Column };
    let res = app.edit(if is_rows { "Rows" } else { "Columns" }, |d, h| {
        let mut n = cur;
        let mut res = Ok(());
        while res.is_ok() && n < want {
            res = d.table_insert(h, id, axis, n, n - 1);
            n += 1;
        }
        while res.is_ok() && n > want.max(1) {
            res = d.table_delete(h, id, axis, n - 1);
            n -= 1;
        }
        res
    });
    if let Some(Err(e)) = res {
        app.notify(e.to_string());
    }
    if let Some(s) = app.sel {
        let (rows, cols) = (if is_rows { want } else { app.table(id).map(|(_, t)| t.rows).unwrap_or(1) }, if is_rows { app.table(id).map(|(_, t)| t.cols).unwrap_or(1) } else { want });
        let fit = |p: (u32, u32)| (p.0.min(rows.max(1) - 1), p.1.min(cols.max(1) - 1));
        app.sel = Some(Sel { anchor: fit(s.anchor), cursor: fit(s.cursor), ..s });
    }
}

/// The table's column and row borders: drag one to resize that column / row (the table grows
/// or shrinks with it). The table's own handles win over the borders under them.
fn borders(app: &mut App, ui: &mut egui::Ui, v: &View, hot: &mut Vec<Rect>) {
    let id = v.id;
    let t = &v.t;
    let (w, h) = v.size();
    let mut lines: Vec<(bool, u32, Rect)> = Vec::new();
    let mut y = 0.0;
    for (i, rh) in t.row_heights.iter().enumerate() {
        y += rh;
        let (a, b) = (v.at(0.0, y), v.at(w, y));
        lines.push((true, i as u32, Rect::from_min_max(egui::pos2(a.x, a.y - 3.0), egui::pos2(b.x, b.y + 3.0))));
    }
    let mut x = 0.0;
    for (i, cw) in t.col_widths.iter().enumerate() {
        x += cw;
        let (a, b) = (v.at(x, 0.0), v.at(x, h));
        lines.push((false, i as u32, Rect::from_min_max(egui::pos2(a.x - 3.0, a.y), egui::pos2(b.x + 3.0, b.y))));
    }
    // the selection handles (shown while no cells are selected) cut out of the lines
    if app.sel.is_none() {
        let (a, b) = (v.at(0.0, 0.0), v.at(w, h));
        let handles: Vec<Rect> = [a.x, (a.x + b.x) / 2.0, b.x].iter().flat_map(|&x| [a.y, (a.y + b.y) / 2.0, b.y].map(|y| Rect::from_center_size(egui::pos2(x, y), vec2(14.0, 14.0)))).collect();
        lines = lines
            .into_iter()
            .flat_map(|(rows, i, r)| {
                let mut pieces = vec![r];
                for hr in handles.iter().filter(|hr| hr.intersects(r)) {
                    pieces = pieces
                        .into_iter()
                        .flat_map(|p| {
                            if !hr.intersects(p) {
                                return vec![p];
                            }
                            if rows {
                                vec![Rect::from_x_y_ranges(p.min.x..=hr.min.x, p.y_range()), Rect::from_x_y_ranges(hr.max.x..=p.max.x, p.y_range())]
                            } else {
                                vec![Rect::from_x_y_ranges(p.x_range(), p.min.y..=hr.min.y), Rect::from_x_y_ranges(p.x_range(), hr.max.y..=p.max.y)]
                            }
                        })
                        .filter(|p| p.width() > 1.0 && p.height() > 1.0)
                        .collect();
                }
                pieces.into_iter().map(move |p| (rows, i, p))
            })
            .collect();
    }
    let pointer = ui.input(|i| i.pointer.interact_pos());
    for (k, (rows, i, r)) in lines.into_iter().enumerate() {
        let resp = ui.interact(r, ui.scope_id().with(("table-border", id, rows, i, k)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if rows { egui::CursorIcon::ResizeRow } else { egui::CursorIcon::ResizeColumn });
            hot.push(r);
        }
        if resp.drag_started() {
            let size = if rows { t.row_heights[i as usize] } else { t.col_widths[i as usize] };
            if let Some(p) = ui.input(|inp| inp.pointer.press_origin()).or(pointer) {
                with(|u| u.border_drag = Some((id, rows, i, size, p)));
            }
        }
    }
    let Some((bid, rows, i, size, start)) = with(|u| u.border_drag) else { return };
    if bid != id {
        with(|u| u.border_drag = None);
        return;
    }
    let Some(p) = pointer.or(ui.input(|i| i.pointer.latest_pos())) else { return };
    let delta = if rows { p.y - start.y } else { p.x - start.x } / v.zoom;
    let new = (size + delta).max(if rows { 12.0 } else { 20.0 });
    let before: f32 = if rows { t.row_heights[..i as usize].iter().sum() } else { t.col_widths[..i as usize].iter().sum() };
    let painter = ui.painter();
    let (a, b) = if rows { (v.at(0.0, before + new), v.at(w, before + new)) } else { (v.at(before + new, 0.0), v.at(before + new, h)) };
    painter.line_segment([a, b], Stroke::new(2.0, theme::ACCENT()));
    tip(painter, p, format!("{} {:.0} pt", if rows { "Height" } else { "Width" }, new));
    ui.ctx().request_repaint();
    if !ui.input(|i| i.pointer.primary_down()) {
        with(|u| u.border_drag = None);
        if (new - size).abs() > 0.5 {
            app.edit(if rows { "Resize Row" } else { "Resize Column" }, |d, h| d.set_table_sizes(h, id, rows, &[(i, new)]));
        }
    }
}

/// The selected cells: a thin blue outline with round handles at two corners, and a yellow dot
/// at the middle of the bottom / right edge when pointed at; dragging the dot fills the cells it
/// covers (autofill).
fn cell_selection(app: &mut App, ui: &mut egui::Ui, v: &View, hot: &mut Vec<Rect>) {
    let Some(s) = app.sel.filter(|s| s.table == v.id) else {
        with(|u| u.fill_drag = None);
        return;
    };
    let (r0, c0, r1, c1) = app.with_merges(v.id, s.block());
    let r = v.block(r0, c0, r1, c1);
    let p = ui.painter().clone();
    let blue = theme::ACCENT();
    p.rect_filled(r, 0.0, blue.gamma_multiply(0.10));
    p.rect_stroke(r, 0.0, Stroke::new(1.5, blue), StrokeKind::Middle);
    for c in [r.left_top(), r.right_bottom()] {
        p.circle(c, 3.5, Color32::WHITE, Stroke::new(1.2, blue));
    }
    let yellow = Color32::from_rgb(0xf5, 0xc2, 0x11);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let dragging_cells = with(|u| u.cell_drag.is_some());
    for (down, dot) in [(true, r.center_bottom()), (false, r.right_center())] {
        let hit = Rect::from_center_size(dot, vec2(12.0, 12.0));
        let resp = ui.interact(hit, ui.scope_id().with(("autofill", v.id, down)), Sense::drag());
        let show = !dragging_cells && (with(|u| u.fill_drag.is_some_and(|f| f.1 == down)) || resp.hovered() || pointer.is_some_and(|q| (q - dot).length() < 14.0));
        if show {
            p.circle(dot, 4.5, yellow, Stroke::new(1.0, Color32::WHITE));
            ui.ctx().set_cursor_icon(if down { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal });
            hot.push(hit);
        }
        if resp.drag_started() {
            with(|u| u.fill_drag = Some((v.id, down)));
        }
    }
    let Some((fid, down)) = with(|u| u.fill_drag) else { return };
    if fid != v.id {
        with(|u| u.fill_drag = None);
        return;
    }
    let Some(q) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let lp = v.local(q);
    let (to_r1, to_c1) = if down { (index_at(&v.t.row_heights, lp.y, true).map(|r| v.model_row(r)).unwrap_or(r1).max(r1), c1) } else { (r1, index_at(&v.t.col_widths, lp.x, true).unwrap_or(c1).max(c1)) };
    p.rect_stroke(v.block(r0, c0, to_r1, to_c1), 0.0, Stroke::new(3.0, yellow), StrokeKind::Middle);
    ui.ctx().request_repaint();
    if !ui.input(|i| i.pointer.primary_down()) {
        with(|u| u.fill_drag = None);
        if (to_r1, to_c1) != (r1, c1) {
            let tid = v.id;
            if let Some(Err(e)) = app.edit("Autofill", |d, h| d.autofill(h, tid, (r0, c0, r1, c1), (r0, c0, to_r1, to_c1))) {
                app.notify(e.to_string());
            }
            app.sel = Some(Sel { table: tid, anchor: (r0, c0), cursor: (to_r1, to_c1) });
        }
    }
}

/// The cell references in a formula, in order: ((row, col), (row, col)) blocks.
fn formula_refs(text: &str) -> Vec<((u32, u32), (u32, u32))> {
    let parse = |w: &str| -> Option<(u32, u32)> {
        let w = w.replace('$', "");
        let split = w.find(|c: char| c.is_ascii_digit())?;
        let (l, d) = w.split_at(split);
        if l.is_empty() || l.len() > 3 || !l.chars().all(|c| c.is_ascii_alphabetic()) || !d.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let col = l.to_ascii_uppercase().bytes().fold(0u32, |a, c| a * 26 + u32::from(c - b'A' + 1)) - 1;
        Some((d.parse::<u32>().ok()?.checked_sub(1)?, col))
    };
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_str = false;
    for ch in text.chars() {
        if ch == '"' {
            in_str = !in_str;
        }
        if !in_str && (ch.is_ascii_alphanumeric() || ch == '$' || ch == ':') {
            word.push(ch);
        } else if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
        .iter()
        .filter_map(|w| match w.split_once(':') {
            Some((a, b)) => Some((parse(a)?, parse(b)?)),
            None => parse(w).map(|a| (a, a)),
        })
        .collect()
}

/// Take a key press with exactly these modifiers (Shift or not, nothing else) out of the input.
fn take_key(i: &mut egui::InputState, key: Key, shift: bool) -> bool {
    let want = egui::Modifiers { shift, ..egui::Modifiers::NONE };
    let before = i.events.len();
    i.events.retain(|e| !matches!(e, Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && *modifiers == want));
    i.events.len() != before
}

/// The text look of a cell being edited, as the page draws it (kn-ui's cellfmt: the cell's own
/// font face, loaded from the file the page uses, its size, colour, bold / italic, underline,
/// strike, letter and line spacing); a formula keeps the plain formula bar look.
fn cell_text_format(app: &mut App, ui: &egui::Ui, cs: &pg_core::kn_model::CharStyle, spacing: &pg_core::kn_model::LineSpacing, font_px: f32, zoom: f32, formula: bool) -> egui::TextFormat {
    if formula {
        return egui::TextFormat { font_id: egui::FontId::proportional(font_px), color: Color32::BLACK, ..Default::default() };
    }
    let face = if cs.font_name.is_empty() { None } else { app.canvas.tiles.renderer.fonts.face_data(&cs.font_name, cs.bold, cs.italic) };
    let family = kn_ui::cellfmt::face_family(ui.ctx(), face);
    kn_ui::cellfmt::cell_format(ui, family, cs, spacing, font_px, zoom)
}

/// The cell editor, in the cell's own size, colour and alignment (a formula gets Keydeck's
/// formula bar). Return enters the cell, Shift+Return starts a new line in it, Tab moves on,
/// Escape cancels. Returns the editor's screen rect.
/// The editor's text laid out in the rich cell's runs: what's unchanged from `orig` (the
/// same start and end) keeps its run's look, typed text takes the look before it.
fn rich_job(text: &str, orig: &str, runs: &[(usize, usize, egui::TextFormat)], base: &egui::TextFormat) -> egui::text::LayoutJob {
    let pre = orig.char_indices().zip(text.chars()).take_while(|((_, a), b)| a == b).last().map_or(0, |((i, a), _)| i + a.len_utf8());
    let max_suf = (orig.len() - pre).min(text.len() - pre);
    let suf = orig.chars().rev().zip(text.chars().rev()).take_while(|(a, b)| a == b).scan(0usize, |n, (a, _)| {
        *n += a.len_utf8();
        (*n <= max_suf).then_some(a.len_utf8())
    }).sum::<usize>();
    // the run at a place in `orig` (the one before it between runs: paragraph breaks)
    let run_at = |o: usize| -> usize {
        runs.iter().position(|(a, b, _)| o >= *a && o < *b).or_else(|| runs.iter().rposition(|(a, _, _)| *a <= o)).unwrap_or(0)
    };
    let mut job = egui::text::LayoutJob::default();
    let mut cur: Option<(usize, usize)> = None; // (run, start byte in text)
    for (j, _) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        let k = if j >= text.len() {
            usize::MAX
        } else if j < pre {
            run_at(j)
        } else if j >= text.len() - suf {
            run_at(orig.len() - (text.len() - j))
        } else {
            run_at(pre.saturating_sub(1))
        };
        match cur {
            Some((rk, start)) if rk != k => {
                let mut f = runs[rk].2.clone();
                f.line_height = base.line_height;
                job.append(&text[start..j], 0.0, f);
                cur = Some((k, j));
            }
            None => cur = Some((k, j)),
            _ => {}
        }
    }
    if job.sections.is_empty() {
        job = egui::text::LayoutJob::single_section(text.to_string(), base.clone());
    }
    job
}

fn cell_editor(app: &mut App, ui: &mut egui::Ui, v: &View) -> Option<Rect> {
    let (id, r, c, mut text, first) = with(|u| u.cell.take())?;
    // (r is the table's row; lr where this part shows it)
    let Some(lr) = v.local_row(r).filter(|_| id == v.id && c < v.t.cols) else {
        // (a cell on another page's part of this table: kept, drawn there next frame)
        if id == v.id {
            with(|u| u.cell = Some((id, r, c, text, first)));
        }
        return None;
    };
    let (x, y, w, h) = cell_box(&v.t, lr, c);
    let cell = Rect::from_min_size(v.at(x, y), vec2(w, h) * v.zoom);
    let formula = text.trim_start().starts_with('=');
    // a row split over two pages: the cell's second half on the next page (the text goes on there)
    with(|u| u.edit_cont = None);
    let cont: Option<Rect> = if formula {
        None
    } else {
        other_views(app, id, v.page).into_iter().filter(|ov| ov.page > v.page).find_map(|ov| {
            let lr2 = ov.local_row(r)?;
            let (x2, y2, w2, h2) = cell_box(&ov.t, lr2, c);
            Some(Rect::from_min_size(ov.at(x2, y2), vec2(w2, h2) * ov.zoom))
        })
    };
    let style = v.t.cell_styles.get((lr * v.t.cols + c) as usize).cloned().unwrap_or_default();
    let c32 = |k: pg_core::kn_model::Color| Color32::from_rgba_unmultiplied((k.r * 255.0) as u8, (k.g * 255.0) as u8, (k.b * 255.0) as u8, (k.a * 255.0) as u8);
    // the cell's own text look (a rich text cell, as Word cells mostly are: its first run's)
    let rich_style = v.t.rich.get((lr * v.t.cols + c) as usize).and_then(|b| b.as_ref()).and_then(|b| b.paragraphs.iter().flat_map(|p| &p.runs).map(|run| run.style.clone()).find(|s| s.size > 0.0));
    let cs = rich_style.unwrap_or_else(|| style.text.clone());
    let font_px = if formula { 14.0 } else { (if cs.size > 0.0 { cs.size } else { 11.0 }) * v.zoom };
    let mut format = cell_text_format(app, ui, &cs, &style.para.line_spacing, font_px, v.zoom, formula);
    // a rich text cell's runs, each in its own look (Word cells: a line in italic grey under
    // one in black…), as byte ranges of its text
    let rich_tb = if formula { None } else { v.t.rich.get((lr * v.t.cols + c) as usize).and_then(|b| b.as_ref()).cloned() };
    let runs: Vec<(usize, usize, egui::TextFormat)> = rich_tb
        .iter()
        .flat_map(|tb| tb.paragraphs.iter().flat_map(|p| p.runs.iter()))
        .filter(|run| run.end > run.start)
        .map(|run| {
            let px = (if run.style.size > 0.0 { run.style.size } else { 11.0 }) * v.zoom;
            (run.start, run.end, cell_text_format(app, ui, &run.style, &style.para.line_spacing, px, v.zoom, false))
        })
        .collect();
    let orig_rich = rich_tb.map(|tb| tb.text).unwrap_or_default();
    let measure = |ui: &egui::Ui, t: &str, w: f32| {
        let mut job = egui::text::LayoutJob::single_section(t.to_string(), format.clone());
        job.wrap.max_width = w;
        ui.fonts_mut(|f| f.layout_job(job)).size().y
    };
    let edit_id = egui::Id::unique(("cell-editor", id));
    let focused = ui.memory(|m| m.has_focus(edit_id));
    // Return enters the cell, Tab moves on; Shift+Return is left to the editor (a new line)
    let (enter, tab, back_tab) = if focused {
        // (egui's consume_key ignores Shift, so the modifiers are matched exactly here)
        ui.input_mut(|i| (take_key(i, Key::Enter, false), take_key(i, Key::Tab, false), take_key(i, Key::Tab, true)))
    } else {
        (false, false, false)
    };
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    let mut accept = false;
    let mut cancel = false;
    let back = match &style.fill {
        pg_core::kn_model::Fill::Color(k) if k.a > 0.99 => c32(*k),
        pg_core::kn_model::Fill::Gradient { stops, .. } if !stops.is_empty() => c32(stops[0].1).to_opaque(),
        _ => Color32::WHITE,
    };
    let (rect, area) = if formula {
        let colors = [Color32::from_rgb(0x35, 0x84, 0xe4), Color32::from_rgb(0xff, 0x78, 0x00), Color32::from_rgb(0x91, 0x41, 0xac), Color32::from_rgb(0xe0, 0x1b, 0x24), Color32::from_rgb(0x26, 0xa2, 0x69)];
        for (k, (a, b)) in formula_refs(&text).into_iter().enumerate() {
            if a.0 < v.t.rows && b.0 < v.t.rows && a.1 < v.t.cols && b.1 < v.t.cols {
                let col = colors[k % colors.len()];
                ui.painter().rect(v.block(a.0, a.1, b.0, b.1), 2.0, col.gamma_multiply(0.15), Stroke::new(1.5, col), StrokeKind::Middle);
            }
        }
        let bar_h = 28.0;
        let bar = Rect::from_min_size(egui::pos2(cell.min.x - 1.0, cell.center().y - bar_h / 2.0), vec2(cell.width().max(280.0), bar_h));
        let p = ui.painter();
        p.rect_filled(bar.translate(vec2(0.0, 2.0)).expand(1.0), 8.0, Color32::from_black_alpha(40));
        p.rect(bar, 7.0, Color32::WHITE, Stroke::new(1.0, theme::tint(Color32::from_gray(0xb8))), StrokeKind::Outside);
        let fx = Rect::from_min_size(bar.min, vec2(30.0, bar_h));
        p.rect_filled(fx, egui::CornerRadius { nw: 7, sw: 7, ne: 0, se: 0 }, theme::tint(Color32::from_gray(0xf2)));
        p.vline(fx.max.x, bar.y_range(), Stroke::new(1.0, theme::tint(Color32::from_gray(0xd8))));
        theme::centered(p, fx.center(), "ƒx", egui::FontId::proportional(13.0), theme::tint(Color32::from_gray(0x60)));
        let ok = Rect::from_center_size(bar.right_center() - vec2(15.0, 0.0), vec2(20.0, 20.0));
        let no = Rect::from_center_size(bar.right_center() - vec2(39.0, 0.0), vec2(20.0, 20.0));
        p.circle_filled(ok.center(), 9.0, Color32::from_rgb(0x2e, 0xc2, 0x7e));
        theme::centered(p, ok.center(), "✓", egui::FontId::proportional(12.0), Color32::WHITE);
        p.circle_filled(no.center(), 9.0, Color32::from_rgb(0xe0, 0x1b, 0x24));
        theme::centered(p, no.center(), "✕", egui::FontId::proportional(11.0), Color32::WHITE);
        accept = ui.interact(ok, ui.scope_id().with("formula-ok"), Sense::click()).clicked();
        cancel = ui.interact(no, ui.scope_id().with("formula-cancel"), Sense::click()).clicked();
        (Rect::from_min_max(egui::pos2(fx.max.x + 6.0, bar.center().y - 9.0), egui::pos2(no.min.x - 6.0, bar.center().y + 9.0)), bar)
    } else {
        // in place, over the cell's own background; it grows down for the lines it needs (a
        // split cell keeps its half: the rest of its lines go on in the half on the next page)
        let [pl, pt, pr, pb] = style.padding.map(|x| x * v.zoom);
        let text_h = measure(ui, if text.is_empty() { " " } else { &text }, (cell.width() - pl - pr).max(10.0));
        let need = text_h + pt + pb;
        let area = if cont.is_some() { cell } else { Rect::from_min_size(cell.min, vec2(cell.width(), cell.height().max(need))) };
        ui.painter().rect_filled(area, 0.0, back);
        let inner = Rect::from_min_max(area.min + vec2(pl, pt), area.max - vec2(pr, pb));
        let top = match style.valign {
            pg_core::kn_model::VAlign::Top => inner.min.y,
            pg_core::kn_model::VAlign::Middle => inner.center().y - text_h / 2.0,
            pg_core::kn_model::VAlign::Bottom => inner.max.y - text_h,
        };
        // while the text fits the cell, its first line sits on the page's own baseline (the
        // page sets it from the font's ascent and leading, lower than egui's)
        let top = if need <= cell.height() + 0.5 {
            let tb = kn_render::table::cell_box(&v.t, (lr * v.t.cols + c) as usize, if text.is_empty() { "x" } else { &text }, &style);
            let tl = kn_render::text::layout(&mut app.canvas.tiles.renderer.fonts, &tb, w, h, false, false);
            // lines as far apart as the page sets them
            if let Some(pitch) = kn_ui::cellfmt::pitch(&tl.lines.iter().map(|l| (l.baseline, l.height)).collect::<Vec<_>>()) {
                format.line_height = Some(pitch * v.zoom);
            }
            match tl.lines.first() {
                Some(l) => cell.min.y + l.baseline * v.zoom - kn_ui::cellfmt::baseline(ui, &format),
                None => top,
            }
        } else {
            top
        };
        (Rect::from_min_size(egui::pos2(inner.min.x, top.max(inner.min.y)), vec2(inner.width().max(10.0), text_h)), area)
    };
    let halign = match style.align {
        _ if formula => egui::Align::Min,
        pg_core::kn_model::Align::Center => egui::Align::Center,
        pg_core::kn_model::Align::Right => egui::Align::Max,
        pg_core::kn_model::Align::Natural if text.trim().parse::<f64>().is_ok() => egui::Align::Max,
        _ => egui::Align::Min,
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let fmt = format.clone();
    let mut layouter = move |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = if runs.is_empty() { egui::text::LayoutJob::single_section(buf.as_str().to_string(), fmt.clone()) } else { rich_job(buf.as_str(), &orig_rich, &runs, &fmt) };
        job.wrap.max_width = wrap;
        job.halign = halign;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    // a split cell: the lines that fit this half show here, the rest in the next page's half
    let cut_y = cont.map(|_| {
        let g = layouter(ui, &text as &dyn egui::TextBuffer, rect.width());
        let room = area.max.y - style.padding[3] * v.zoom - rect.min.y;
        g.rows.iter().find(|row| row.rect().max.y > room + 0.5).map_or(g.rect.height(), |row| row.rect().min.y)
    });
    if let Some(cy) = cut_y {
        child.set_clip_rect(Rect::from_min_max(area.min, egui::pos2(area.max.x, (rect.min.y + cy).min(area.max.y))).intersect(ui.clip_rect()));
    }
    // (a press that keeps the editor, such as one in a split cell's second half, is still being
    // held: losing the focus to it isn't leaving the cell)
    let held_at_start = with(|u| u.edit_hold);
    let edit = egui::TextEdit::multiline(&mut text)
        .id(edit_id)
        .layouter(&mut layouter)
        .align(egui::Align2([halign, egui::Align::Min]))
        .margin(egui::Margin::ZERO)
        .frame(egui::Frame::NONE)
        .desired_rows(1)
        .desired_width(rect.width());
    let out = edit.show(&mut child);
    let resp = out.response.clone();
    // the selection, as bytes of the text (word-level bold, italic … : format_selection)
    let sel = out.cursor_range.map(|cr| {
        let [x, y] = cr.sorted_cursors();
        let byte = |ci: usize| text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b);
        (byte(x.index.0), byte(y.index.0))
    });
    // (kept while the focus is away: a click on the inspector's Bold takes the focus first)
    if sel.is_some() {
        with(|u| u.edit_sel = sel);
    }
    // the double-click that opened the editor pressed on the page, so egui takes its release
    // (some frames later with a real mouse) for a click elsewhere and drops the focus: keep it
    if with(|u| u.edit_hold) {
        resp.request_focus();
        if !ui.input(|i| i.pointer.any_down()) {
            with(|u| u.edit_hold = false);
        }
    }
    let rows = out.galley.rows.len().max(1);
    if !formula {
        ui.painter().rect_stroke(area, 0.0, Stroke::new(2.0, theme::ACCENT()), StrokeKind::Outside);
    }
    // the second half: the lines past the cut, on the cell's background in the next page's half
    let mut cont_click = None;
    if let (Some(cc), Some(cy)) = (cont, cut_y) {
        let [_, pt2, _, _] = style.padding.map(|x| x * v.zoom);
        let origin = egui::pos2(out.galley_pos.x + (cc.min.x - cell.min.x), cc.min.y + pt2 - cy);
        // (text only below the half's top inset: nothing of the first half's lines peeks in)
        let clip = Rect::from_min_max(egui::pos2(cc.min.x, cc.min.y + pt2), cc.max).intersect(ui.clip_rect());
        ui.painter().with_clip_rect(cc.intersect(ui.clip_rect())).rect_filled(cc, 0.0, back);
        let p = ui.painter().with_clip_rect(clip);
        p.galley(origin, out.galley.clone(), theme::tint(Color32::BLACK));
        // the selection and caret past the cut
        if let Some(cr) = out.cursor_range {
            let [a, b] = cr.sorted_cursors();
            if a != b {
                for row in out.galley.rows.iter().filter(|row| row.rect().min.y >= cy - 0.5) {
                    let ra = out.galley.pos_from_cursor(a);
                    let rb = out.galley.pos_from_cursor(b);
                    let rr = row.rect();
                    if rb.max.y <= rr.min.y + 0.5 || ra.min.y >= rr.max.y - 0.5 {
                        continue;
                    }
                    let x0 = if ra.min.y >= rr.min.y - 0.5 { ra.min.x } else { rr.min.x };
                    let x1 = if rb.max.y <= rr.max.y + 0.5 { rb.min.x } else { rr.max.x };
                    p.rect_filled(Rect::from_min_max(egui::pos2(x0, rr.min.y), egui::pos2(x1, rr.max.y)).translate(origin.to_vec2()), 0.0, theme::ACCENT().gamma_multiply(0.3));
                }
            }
            if resp.has_focus() {
                let cr_rect = out.galley.pos_from_cursor(cr.primary);
                if cr_rect.min.y >= cy - 0.5 {
                    let c0 = origin + cr_rect.min.to_vec2();
                    p.line_segment([c0, c0 + vec2(0.0, cr_rect.height())], Stroke::new(2.0, theme::ACCENT()));
                }
            }
        }
        ui.painter().rect_stroke(cc, 0.0, Stroke::new(2.0, theme::ACCENT()), StrokeKind::Outside);
        with(|u| u.edit_cont = Some(cc));
        // a press in the second half: the caret there
        if let Some(q) = ui.input(|i| i.pointer.press_origin()).filter(|q| cc.contains(*q) && ui.input(|i| i.pointer.primary_pressed())) {
            cont_click = Some(out.galley.cursor_from_pos(q - origin));
        }
    }
    if let Some(cur) = cont_click {
        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(cur)));
        st.store(ui.ctx(), edit_id);
        resp.request_focus();
        // (the press was outside the editor's own field: keep the focus until it's released)
        with(|u| {
            u.cell = Some((id, r, c, text, false));
            u.edit_hold = true;
        });
        return Some(area);
    }
    if first {
        with(|u| {
            u.edit_rows = rows;
            u.edit_orig = None;
        });
        resp.request_focus();
        // the caret after what is there (a fresh editor would otherwise start with no caret)
        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        let n = text.chars().count();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
        st.store(ui.ctx(), edit_id);
        with(|u| u.cell = Some((id, r, c, text, false)));
        return Some(area);
    }
    // Escape in words: done, the words kept (Pages: Escape leaves the text and selects the
    // cell); a formula's Escape (or its ✕) cancels it, as Values
    if esc && !formula {
        with(|u| {
            u.cell = Some((id, r, c, text, false));
            u.edit_orig = None;
        });
        commit(app);
        app.sel = Some(Sel::cell(id, r, c));
        return Some(area);
    }
    if esc || cancel {
        // the text written while typing goes back to what the cell held
        if let Some(orig) = with(|u| u.edit_orig.take()) {
            let rich = rich_storage(app, id, r, c);
            app.edit("Typing", |d, h| {
                let r2 = write_typed(d, h, rich, id, r, c, &orig);
                d.recalc_formulas(h, id);
                r2
            });
            app.flow_cache.forget_pieces();
        }
        return Some(area);
    }
    // a click outside the page (the inspector: its Text tab formats this cell) leaves the
    // editor open; a click back in the cell takes up the typing again
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let off_page = pointer.is_some_and(|p| !ui.clip_rect().contains(p));
    if resp.lost_focus() && off_page && !(enter || tab || back_tab || accept) {
        with(|u| u.cell = Some((id, r, c, text, false)));
        return Some(area);
    }
    // (not typing, and a press on the page outside the cell: done)
    let in_cont = |p: Pos2| cont.is_some_and(|cc| cc.contains(p));
    let pressed_elsewhere = !resp.has_focus() && ui.input(|i| i.pointer.primary_pressed()) && pointer.is_some_and(|p| ui.clip_rect().contains(p) && !area.contains(p) && !in_cont(p));
    let held = held_at_start || with(|u| u.edit_hold);
    if (resp.lost_focus() && !held) || enter || tab || back_tab || accept || pressed_elsewhere {
        with(|u| u.cell = Some((id, r, c, text, false)));
        commit(app);
        app.sel = Some(Sel::cell(id, r, c));
        if tab || back_tab {
            tab_move(app, back_tab);
        }
        return Some(area);
    }
    // the row grows with the text while typing (Pages): the cell is written when the editor's
    // line count changes; Return still enters it as one step
    if !formula && with(|u| std::mem::replace(&mut u.edit_rows, rows)) != rows && text.contains('\n') | (rows > 1) {
        let tid = id;
        // (a trailing new line counts as a line: a space holds it until Return writes the text)
        let value = if text.ends_with('\n') { format!("{text} ") } else { text.clone() };
        let orig = table_cell_text(app, tid, r, c);
        with(|u| {
            u.edit_orig.get_or_insert(orig);
        });
        let rich = rich_storage(app, tid, r, c);
        app.edit("Typing", |d, h| {
            let r2 = write_typed(d, h, rich, tid, r, c, &value);
            d.recalc_formulas(h, tid);
            r2
        });
        app.flow_cache.forget_pieces();
    }
    with(|u| u.cell = Some((id, r, c, text, false)));
    Some(area)
}

/// Table > Select ▸, Autofill Cells ▸, Resize Row / Column to Fit Content, Formula > New Formula,
/// Text > Auto-Align Table Cell, Repeat Header Rows on Each Page (Keydeck's tableops, on
/// Letters' cell selection). False when `name` isn't one of them.
pub fn run_command(app: &mut App, name: &str) -> bool {
    let table = app.sel.map(|s| s.table).or_else(|| app.selected_objs().into_iter().find(|id| app.table(*id).is_some()));
    let Some(id) = table else { return false };
    let Some(t) = app.table(id).map(|(_, t)| t.clone()) else { return false };
    let s = app.sel.filter(|s| s.table == id).unwrap_or(Sel { table: id, anchor: (0, 0), cursor: (0, 0) });
    let (r0, c0, r1, c1) = s.block();
    let (cr, cc) = s.cursor;
    let last_row = t.rows.saturating_sub(1);
    let last_col = t.cols.saturating_sub(1);
    let filled_in_row = |r: u32| (0..t.cols).filter(|&c| !cell_text(&t, r, c).trim().is_empty()).collect::<Vec<u32>>();
    let filled_in_col = |c: u32| (0..t.rows).filter(|&r| !cell_text(&t, r, c).trim().is_empty()).collect::<Vec<u32>>();
    commit(app);
    match name {
        "Select > Row" => select_range(app, id, (cr, 0), (cr, last_col)),
        "Select > Column" => select_range(app, id, (0, cc), (last_row, cc)),
        "Select > First Value in Row" | "Select > Last Value in Row" | "Select > Extend to First Value in Row" | "Select > Extend to Last Value in Row" => {
            let f = filled_in_row(cr);
            let target = if name.contains("First") { f.first().copied().unwrap_or(0) } else { f.last().copied().unwrap_or(last_col) };
            if name.contains("Extend") {
                select_range(app, id, (cr, cc), (cr, target));
            } else {
                select_range(app, id, (cr, target), (cr, target));
            }
        }
        "Select > First Value in Column" | "Select > Last Value in Column" | "Select > Extend to First Value in Column" | "Select > Extend to Last Value in Column" => {
            let f = filled_in_col(cc);
            let target = if name.contains("First") { f.first().copied().unwrap_or(0) } else { f.last().copied().unwrap_or(last_row) };
            if name.contains("Extend") {
                select_range(app, id, (cr, cc), (target, cc));
            } else {
                select_range(app, id, (target, cc), (target, cc));
            }
        }
        "Table > Resize Row to Fit Content" | "Table > Resize Column to Fit Content" => {
            let rows = name.contains("Row");
            let idx: Vec<u32> = if rows { (r0..=r1).collect() } else { (c0..=c1).collect() };
            app.edit(if rows { "Fit Height to Content" } else { "Fit Width to Content" }, |d, h| d.fit_table_to_content(h, id, rows, &idx));
        }
        "Table > Repeat Header Rows on Each Page" => {
            let model = app.doc().and_then(|d| d.file.obj(id)).and_then(|m| m.ref_id("tableModel"));
            if let Some(m) = model {
                let on = !app.doc().and_then(|d| d.file.obj(m)).and_then(|mm| mm.bool("repeating_header_rows_enabled")).unwrap_or(false);
                app.edit("Repeat Header Rows", |d, h| {
                    d.touch(h, m);
                    if let Some(mm) = d.file.obj_mut(m) {
                        mm.set_bool("repeating_header_rows_enabled", on);
                    }
                });
            }
        }
        "Formula > New Formula" => {
            select_range(app, id, (cr, cc), (cr, cc));
            open_editor(app, id, cr, cc, Some("=".into()));
        }
        "Text > Auto-Align Table Cell" => {
            let blocks = app.model_blocks(id, (r0, c0, r1, c1));
            app.edit("Auto-Align", |d, h| {
                for b in &blocks {
                    let _ = d.set_cells_text_prop(h, id, *b, &pg_core::kn_model::format::TextProp::Align(pg_core::kn_model::Align::Natural));
                }
            });
        }
        _ => {
            let n = name.trim_start_matches("Autofill Cells > ");
            if !name.starts_with("Autofill Cells > ") {
                return false;
            }
            let mut edits: Vec<(u32, u32, String)> = Vec::new();
            match n {
                "Autofill from Row Above" if cr > 0 => edits.push((cr, cc, cell_text(&t, cr - 1, cc))),
                "Autofill from Column Before" if cc > 0 => edits.push((cr, cc, cell_text(&t, cr, cc - 1))),
                "Autofill Right" | "Autofill Left" | "Autofill Down" | "Autofill Up" | "Autofill" => {
                    // the first cell(s) on the side the fill starts from set the pattern: two
                    // numbers continue their step, anything else is copied
                    let (along_rows, reverse) = match n {
                        "Autofill Down" => (true, false),
                        "Autofill" => (r1 > r0, false),
                        "Autofill Up" => (true, true),
                        "Autofill Left" => (false, true),
                        _ => (false, false),
                    };
                    let lines: Vec<u32> = if along_rows { (c0..=c1).collect() } else { (r0..=r1).collect() };
                    for line in lines {
                        let mut idx: Vec<u32> = if along_rows { (r0..=r1).collect() } else { (c0..=c1).collect() };
                        if reverse {
                            idx.reverse();
                        }
                        let get = |k: u32| if along_rows { cell_text(&t, k, line) } else { cell_text(&t, line, k) };
                        let first = get(idx[0]);
                        let step = (idx.len() > 2).then(|| (first.trim().parse::<f64>().ok(), get(idx[1]).trim().parse::<f64>().ok())).and_then(|(a, b)| Some((a?, b? - a?)));
                        for (k_i, &k) in idx.iter().enumerate().skip(if step.is_some() { 2 } else { 1 }) {
                            let v = match step {
                                Some((a, d)) => {
                                    let x = a + d * k_i as f64;
                                    if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x}") }
                                }
                                None => first.clone(),
                            };
                            edits.push(if along_rows { (k, line, v) } else { (line, k, v) });
                        }
                    }
                }
                _ => return true,
            }
            if !edits.is_empty() {
                app.edit(n, |d, h| {
                    for (r, c, v) in &edits {
                        let _ = d.set_cell(h, id, *r, *c, &CellInput::parse(v));
                    }
                    d.recalc_formulas(h, id);
                });
            }
        }
    }
    true
}

/// The table commands `run_command` handles.
pub fn is_command(name: &str) -> bool {
    name.starts_with("Select > ")
        || name.starts_with("Autofill Cells > ")
        || matches!(name, "Table > Resize Row to Fit Content" | "Table > Resize Column to Fit Content" | "Table > Repeat Header Rows on Each Page" | "Formula > New Formula" | "Text > Auto-Align Table Cell")
}

#[cfg(test)]
mod clip_tests {
    use super::*;
    use pg_core::kn_model::format::{Dash, FillSpec, StrokeSpec, TextProp};
    use pg_core::kn_model::tablefmt::{BorderEdges, CellFormat};
    use pg_core::kn_model::{CellRange, Color, Fill};

    /// A Letters window on a new Blank document (no window), its settings in a scratch folder.
    fn app() -> App {
        static ENV: std::sync::Once = std::sync::Once::new();
        ENV.call_once(|| {
            let dir = std::env::temp_dir().join(format!("letters-clip-tests-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            // SAFETY: set once, before any test reads the environment through App
            unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
            pg_core::init();
        });
        let mut a = App::with_ctx(&egui::Context::default(), Vec::new());
        a.new_document(false);
        a.refresh();
        a
    }

    fn new_table(a: &mut App) -> ObjId {
        let before: Vec<ObjId> = tables(a);
        a.canvas.obj = None;
        a.canvas.objs.clear();
        crate::insert::insert_object(a, pg_core::objects::NewObject::Table);
        a.refresh();
        *tables(a).iter().find(|t| !before.contains(t)).expect("a new table")
    }

    fn tables(a: &App) -> Vec<ObjId> {
        let mut v: Vec<ObjId> = a.drawables.iter().filter(|d| matches!(d.kind, pg_core::kn_model::DrawableKind::Table(_))).map(|d| d.id).collect();
        v.dedup();
        v
    }

    fn red() -> Color {
        Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }
    }

    /// (text, fill, bold, italic, alignment) of a cell, its value and format.
    fn cell(a: &App, t: ObjId, r: u32, c: u32) -> String {
        let d = a.doc().unwrap();
        let td = pg_core::kn_model::table::table(&d.file, d.file.obj(t).unwrap()).unwrap();
        let i = (r * td.cols + c) as usize;
        let s = &td.cell_styles[i];
        format!("{}|{:?}|{}{}|{:?}|{:?}|{:?}|{:?}", td.cells[i], s.fill, s.text.bold, s.text.italic, s.align, d.cell_values(t).get(&(r, c)), d.cell_format(t, r, c), tableclip::cell_edges(&td, r, c).map(|e| e.map(|e| (e.color, e.width))))
    }

    fn styled(a: &mut App, t: ObjId) {
        a.edit("t", |d, h| {
            d.set_cell(h, t, 0, 0, &CellInput::Text("Name".into())).unwrap();
            d.set_cell(h, t, 1, 0, &CellInput::Number(2.5)).unwrap();
            d.set_cells_format(h, t, (1, 0, 1, 0), &CellFormat::Currency { code: "USD".into(), decimals: Some(2), thousands: true, negative: 0, accounting: false }).unwrap();
            d.set_cells_fill(h, t, (1, 1, 1, 1), Some(&FillSpec::Color(red()))).unwrap();
            d.set_cell(h, t, 1, 1, &CellInput::Text("red".into())).unwrap();
            d.set_cells_text_prop(h, t, (1, 1, 1, 1), &TextProp::Italic(true)).unwrap();
            d.set_cells_border(h, t, (1, 0, 1, 0), BorderEdges::Bottom, Some(&StrokeSpec { color: red(), width: 2.0, dash: Dash::Solid })).unwrap();
            d.set_cell(h, t, 2, 0, &CellInput::Text("two wide".into())).unwrap();
            d.merge_cells(h, t, CellRange { row: 2, col: 0, rows: 1, cols: 2 }).unwrap();
        });
        a.refresh();
    }

    /// Letters cells through the suite's clipboard HTML into another Letters table (as another
    /// suite app sends them): the same values, formats, fills, text styles, borders, merge.
    #[test]
    fn cells_through_html() {
        let mut a = app();
        let t = new_table(&mut a);
        styled(&mut a, t);
        let u = new_table(&mut a);
        let html = tableclip::read(a.doc().unwrap(), t, (0, 0, 2, 1), false).unwrap().to_html();
        a.sel = Some(Sel::cell(u, 0, 0));
        let clip = TableClip::from_html(&html).unwrap();
        paste_table_cells(&mut a, &clip);
        a.refresh();
        assert!(a.message.is_none(), "{:?}", a.message);
        for r in 0..3 {
            for c in 0..2 {
                assert_eq!(cell(&a, t, r, c), cell(&a, u, r, c), "cell {r},{c}");
            }
        }
        assert_eq!(a.sel.map(|s| s.block()), Some((0, 0, 2, 1)));
        // one undo step
        a.undo();
        a.refresh();
        assert_ne!(cell(&a, u, 1, 1), cell(&a, t, 1, 1));
    }

    static KEYDECK_TABLE: &[u8] = include_bytes!("../../../../keynote-linux/crates/kn-model/data/donors/R2-table-values.key");

    /// A whole table copied in Keydeck (or Values) pasted in a document: a new table of its
    /// size, column widths and cells.
    #[test]
    fn whole_table_from_keydeck() {
        let mut k = pg_core::kn_model::Document::from_file(pg_core::kn_format::KeyFile::from_zip(KEYDECK_TABLE).unwrap());
        let kt = k.file.objects_of("TST.TableInfoArchive").next().unwrap().0;
        let mut h = pg_core::kn_model::edit::History::default();
        k.begin(&mut h, "t");
        tableclip::resize(&mut k, &mut h, kt, 3, 2).unwrap();
        k.set_cell(&mut h, kt, 1, 1, &CellInput::Number(42.0)).unwrap();
        k.set_cells_fill(&mut h, kt, (2, 0, 2, 0), Some(&FillSpec::Color(red()))).unwrap();
        k.set_table_sizes(&mut h, kt, false, &[(1, 133.0)]);
        k.end(&mut h);
        let clip = TableClip::from_html(&tableclip::read(&k, kt, (0, 0, 0, 0), true).unwrap().to_html()).unwrap();
        let mut a = app();
        let before = tables(&a);
        paste_new_table(&mut a, &clip);
        let u = *tables(&a).iter().find(|t| !before.contains(t)).expect("a new table");
        let d = a.doc().unwrap();
        let td = pg_core::kn_model::table::table(&d.file, d.file.obj(u).unwrap()).unwrap();
        assert_eq!((td.rows, td.cols), (3, 2));
        assert!((td.col_widths[1] - 133.0).abs() < 0.5, "{:?}", td.col_widths);
        assert_eq!(d.cell_values(u).get(&(1, 1)), Some(&pg_core::kn_model::table::CellValue::Number(42.0)));
        assert_eq!(td.cell_styles[4].fill, Fill::Color(red()));
        // the insertion and the paste are one step
        a.undo();
        a.refresh();
        assert_eq!(tables(&a), before);
    }

    /// A table copied in LibreOffice Calc pasted over Letters cells.
    #[test]
    fn libreoffice_cells() {
        let mut a = app();
        let t = new_table(&mut a);
        a.sel = Some(Sel::cell(t, 1, 1));
        let clip = TableClip::from_html("<table><tr><td bgcolor=\"#FF0000\"><b>Total</b></td><td align=\"right\">12</td></tr></table>").unwrap();
        paste_table_cells(&mut a, &clip);
        a.refresh();
        let s = cell(&a, t, 1, 1);
        assert!(s.starts_with("Total|Color(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })|truefalse"), "{s}");
        assert_eq!(a.doc().unwrap().cell_values(t).get(&(1, 2)), Some(&pg_core::kn_model::table::CellValue::Number(12.0)));
    }




}
