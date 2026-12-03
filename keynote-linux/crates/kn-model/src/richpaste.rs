//! Pasting formatted text from another app (`richtext::InPara`s read from the clipboard's HTML
//! or RTF) into a text storage: the text, then what its writer chose: bold, italic, underline,
//! strikethrough, super- / subscript and bulleted or numbered lists with their levels.  The
//! rest (font, size, colour) is the text's own, where it lands.  Keydeck and Values use this for
//! text boxes, shapes and cells being edited; Letters has its own (headings, links).

use kn_format::{Msg, ObjId};

use crate::edit::History;
use crate::format::TextProp;
use crate::richtext::InPara;
use crate::textedit::byte_to_u16;
use crate::Document;

/// The paragraphs as one text (a line break inside a paragraph is U+2028) and where each starts.
pub fn joined(paras: &[InPara]) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut starts = Vec::new();
    for (i, p) in paras.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        starts.push(text.len());
        text.push_str(&p.text().replace(['\n', '\r'], "\u{2028}"));
    }
    (text, starts)
}

/// Formatted paragraphs for a paste of `text` into table cells, one paragraph a row: None when
/// the text is a grid (tabs) or its lines aren't the paragraphs.
pub fn for_cells<'a>(paras: &'a [InPara], text: &str) -> Option<&'a [InPara]> {
    let lines = text.trim_end_matches(['\n', '\r']).lines().count();
    (!text.contains('\t') && lines == paras.len() && paras.iter().all(|p| !p.text().contains('\n'))).then_some(paras)
}

impl Document {
    /// The named list style `name` ("Bullet", "Numbered", "None").
    fn list_style_named(&self, name: &str) -> Option<ObjId> {
        self.file
            .objects_of("TSWP.ListStyleArchive")
            .filter(|(_, m)| m.find_super("TSS.StyleArchive").is_some_and(|s| s.bool("is_variation") != Some(true)))
            .find(|(_, m)| m.find_super("TSS.StyleArchive").is_some_and(|s| s.str("name") == Some(name) || s.str("style_identifier").is_some_and(|i| i.ends_with(&format!("liststyle-{name}")))))
            .map(|(id, _)| id)
    }

    /// The list style of the paragraph starting at byte `at` (and of no other).
    fn set_list_style_at(&mut self, h: &mut History, storage: ObjId, at: usize, style: ObjId) -> bool {
        let text = self.storage_text(storage);
        let at16 = byte_to_u16(&text, at.min(text.len()));
        // where the next paragraph starts
        let next16 = text[at.min(text.len())..].find(['\n', '\u{2029}']).map(|i| byte_to_u16(&text, at + i + 1));
        let Some(st) = self.file.obj(storage) else { return false };
        let mut table: Vec<(usize, Option<ObjId>)> =
            st.msg("table_list_style").map(|t| t.msgs("entries").map(|e| (e.u64("character_index").unwrap_or(0) as usize, e.ref_id("object"))).collect()).unwrap_or_default();
        table.sort_by_key(|e| e.0);
        let before = |table: &[(usize, Option<ObjId>)], i: usize| table.iter().take_while(|e| e.0 <= i).last().and_then(|e| e.1);
        if let Some(n) = next16 {
            if !table.iter().any(|e| e.0 == n) {
                let keep = before(&table, n);
                table.push((n, keep));
            }
        }
        table.retain(|e| e.0 != at16);
        table.push((at16, Some(style)));
        table.sort_by_key(|e| e.0);
        self.touch(h, storage);
        let Some(st) = self.file.obj_mut(storage) else { return false };
        let t = st.msg_mut_or_create("table_list_style");
        t.remove("entries");
        for (c, o) in table {
            let mut e = Msg::new("TSWP.ObjectAttributeTable.ObjectAttribute");
            e.set_u64("character_index", c as u64);
            if let Some(o) = o {
                e.set_ref("object", o);
            }
            t.push_msg("entries", e);
        }
        self.file.refresh_refs(storage);
        if let Some(f) = self.file.file_of(storage).map(str::to_string) {
            self.file.ensure_external_refs(&f);
        }
        true
    }

    /// The emphasis of a paragraph's runs, on its text at byte `at` of a storage.
    fn format_runs(&mut self, h: &mut History, storage: ObjId, at: usize, para: &InPara) {
        let mut off = at;
        for (t, f) in &para.runs {
            let len = t.replace(['\n', '\r'], "\u{2028}").len();
            let mut set = |d: &mut Document, prop: TextProp| {
                d.set_text_prop_range(h, storage, off, off + len, &prop);
            };
            if f.bold {
                set(self, TextProp::Bold(true));
            }
            if f.italic {
                set(self, TextProp::Italic(true));
            }
            if f.underline {
                set(self, TextProp::Underline(true));
            }
            if f.strike {
                set(self, TextProp::Strike(true));
            }
            if f.script != 0 {
                set(self, TextProp::Script(f.script));
            }
            off += len;
        }
    }

    /// A formatted paragraph pasted into table cell (row, col), after its text went in as a
    /// value: text with emphasis becomes the cell's rich text (a number, a date or text all
    /// alike stays the value it is).  True when the cell changed.
    pub fn format_cell(&mut self, h: &mut History, table: ObjId, row: u32, col: u32, para: &InPara) -> bool {
        let text = para.text();
        let emphasis = |f: &crate::richtext::RunFmt| f.bold || f.italic || f.underline || f.strike || f.script != 0;
        if !para.runs.iter().any(|r| emphasis(&r.1)) || !text.chars().any(char::is_alphabetic) || text.trim_start().starts_with('=') {
            return false;
        }
        let Ok(storage) = self.set_cell_rich(h, table, row, col, &text.replace(['\n', '\r'], "\u{2028}")) else { return false };
        self.format_runs(h, storage, 0, para);
        true
    }

    /// Replace bytes `start..end` of a storage's text with formatted paragraphs.  Returns the
    /// length of the text put in.
    pub fn paste_rich(&mut self, h: &mut History, storage: ObjId, start: usize, end: usize, paras: &[InPara]) -> usize {
        let (text, starts) = joined(paras);
        self.replace_text(h, storage, start, end, &text);
        for (p, at) in paras.iter().zip(&starts) {
            self.format_runs(h, storage, start + at, p);
        }
        // lists: whole pasted paragraphs only (text pasted into the middle of a line stays in it)
        let whole = |d: &Document, at: usize| at == 0 || d.storage_text(storage)[..at].ends_with(['\n', '\u{2029}']);
        for (i, (p, at)) in paras.iter().zip(&starts).enumerate() {
            let Some((numbered, level)) = p.list else { continue };
            let at = start + at;
            if i == 0 && !whole(self, at) {
                continue;
            }
            let Some(style) = self.list_style_named(if numbered { "Numbered" } else { "Bullet" }) else { continue };
            self.set_list_style_at(h, storage, at, style);
            if level > 0 {
                self.change_list_level(h, storage, at, at, level as i32);
            }
        }
        text.len()
    }
}
