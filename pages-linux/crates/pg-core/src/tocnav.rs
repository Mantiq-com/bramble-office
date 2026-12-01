//! Which paragraphs the table of contents sidebar lists, and how deep each sits.
//!
//! Pages keeps the sidebar's choice in the paragraph styles themselves: a style ticked in the
//! Table of Contents view's Edit list has `show_in_toc_navigator` set in its paragraph
//! properties (a new Blank document ticks Heading only).  A paragraph is listed when its style,
//! or the named style it varies, is ticked.  A file whose styles never mention the property (an
//! old one) lists its heading-type styles instead: Title, Heading, Subheading, Heading 2…

use kn_format::{KeyFile, ObjId};
use kn_model::edit::History;
use kn_model::Document;
use kn_model::style;

const FLAG: &str = "show_in_toc_navigator";

/// The document's choice, read once for a layout.
pub struct TocNav {
    /// The file's styles say which are listed (else: the heading-type styles, by name).
    from_file: bool,
}

fn flag_of(m: &kn_format::Msg) -> Option<bool> {
    m.find_super("TSWP.ParagraphStyleArchive").unwrap_or(m).msg("para_properties").and_then(|p| p.bool(FLAG))
}

/// The name and the template's own identifier ("text-11-paragraphstyle-Heading 1", the same in
/// every language) of the named style `style` is or varies.
fn named<'a>(k: &'a KeyFile, style: Option<ObjId>) -> (&'a str, &'a str) {
    style::chain(k, style)
        .into_iter()
        .filter_map(|m| m.find_super("TSS.StyleArchive"))
        .find(|s| s.bool("is_variation") != Some(true) && s.str("name").is_some_and(|n| !n.is_empty()))
        .map(|s| (s.str("name").unwrap_or(""), s.str("style_identifier").unwrap_or("")))
        .unwrap_or(("", ""))
}

/// A heading-type name's depth: Title 0, Heading 1, Subheading / Heading 2 2, Heading 3 3…
fn name_level(name: &str) -> Option<usize> {
    let n = name.trim().to_lowercase();
    if n == "title" {
        return Some(0);
    }
    if n.starts_with("subheading") || n.starts_with("sub-heading") {
        return Some(2);
    }
    let rest = n.strip_prefix("heading")?;
    Some(rest.trim().parse::<usize>().ok().filter(|l| (1..=9).contains(l)).unwrap_or(1))
}

/// The same from a template identifier, for names in another language.
fn identifier_level(identifier: &str) -> Option<usize> {
    let (_, tail) = identifier.rsplit_once("paragraphstyle-")?;
    // the templates number their extra heading looks on (Blank's "Heading Red" is "Heading 4")
    name_level(tail).map(|l| if l > 3 { 1 } else { l })
}

impl TocNav {
    pub fn new(k: &KeyFile) -> TocNav {
        TocNav { from_file: k.objects_of("TSWP.ParagraphStyleArchive").any(|(_, m)| flag_of(m).is_some()) }
    }

    /// A paragraph in `style` is an entry.
    pub fn listed(&self, k: &KeyFile, style: Option<ObjId>) -> bool {
        if self.from_file {
            style::chain(k, style).into_iter().find_map(flag_of).unwrap_or(false)
        } else {
            let (name, identifier) = named(k, style);
            name_level(name).or_else(|| identifier_level(identifier)).is_some()
        }
    }

    /// How deep its entry sits (1 = top; 0 = the document's title, above them).
    pub fn level(&self, k: &KeyFile, style: Option<ObjId>) -> usize {
        let (name, identifier) = named(k, style);
        name_level(name).or_else(|| identifier_level(identifier)).unwrap_or(1)
    }
}

/// The named paragraph styles and whether each is listed (the sidebar's Edit list).
pub fn styles(doc: &Document) -> Vec<(ObjId, String, bool)> {
    let nav = TocNav::new(&doc.file);
    doc.paragraph_styles().into_iter().map(|(id, name)| (id, name, nav.listed(&doc.file, Some(id)))).collect()
}

fn write(doc: &mut Document, id: ObjId, on: bool) {
    if let Some(m) = doc.file.obj_mut(id) {
        m.msg_mut_or_create("para_properties").set_bool(FLAG, on);
        kn_format::objects::fix_override_count(m);
    }
}

/// List paragraphs in the named style `id`, or stop listing them.
pub fn set_listed(doc: &mut Document, h: &mut History, id: ObjId, on: bool) {
    // a file without the choice gets the one shown so far written into its styles first
    if !TocNav::new(&doc.file).from_file {
        for (other, _, listed) in styles(doc) {
            doc.touch(h, other);
            write(doc, other, listed);
        }
    }
    doc.touch(h, id);
    write(doc, id, on);
}

/// An imported document (Word, Markdown, web page…) lists every heading level it was given
/// styles for, not Blank's Heading alone.
pub fn list_heading_styles(doc: &mut Document) {
    for (id, name) in doc.paragraph_styles() {
        if matches!(name.as_str(), "Title" | "Heading" | "Heading 2" | "Heading 3") {
            write(doc, id, true);
        }
    }
}
