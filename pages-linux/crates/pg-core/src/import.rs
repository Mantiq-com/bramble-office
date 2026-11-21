//! Opening other documents as new Pages documents: Word (.docx), Rich Text (.rtf), Markdown,
//! HTML and plain text. Each reader produces paragraphs (style, list, runs, breaks, pictures)
//! that are written into a Blank document with Pages' own styles (Title, Heading, Heading 2/3,
//! Body) and list styles (Bullet, Numbered).

use kn_model::edit::History;

use crate::Pages;

pub use kn_model::richtext::{from_html, from_rtf, InPara, RunFmt};

/// Write paragraphs into a new Blank document.
pub fn build(paras: &[InPara]) -> Pages {
    let mut p = Pages::new_blank(false);
    crate::tocnav::list_heading_styles(&mut p.doc);
    let Some(body) = p.body_storage() else { return p };
    let mut h = History::default();
    p.doc.begin(&mut h, "Import");
    // the whole text first
    let mut text = String::new();
    let mut starts = Vec::new();
    for (i, para) in paras.iter().enumerate() {
        starts.push(text.len());
        text.push_str(&para.text().replace(['\n', '\r'], "\u{2028}"));
        if i + 1 < paras.len() {
            text.push(if para.page_break_after { '\u{5}' } else { '\n' });
        }
    }
    crate::edit::replace(&mut p.doc, &mut h, body, 0, 0, &text);
    let lists = crate::edit::list_styles(&p.doc);
    let bullet = lists.iter().find(|l| l.1 == "Bullet").map(|l| l.0);
    let numbered = lists.iter().find(|l| l.1 == "Numbered").map(|l| l.0);
    for (i, para) in paras.iter().enumerate() {
        let at = starts[i];
        if para.style != "Body" && !para.style.is_empty() {
            if let Some(s) = crate::edit::para_style_named(&p.doc, &para.style) {
                crate::edit::set_para_style(&mut p.doc, &mut h, body, at, at, s);
            }
        }
        if let Some((num, level)) = para.list {
            let l = if num { numbered } else { bullet };
            if l.is_some() {
                crate::edit::set_list_style(&mut p.doc, &mut h, body, at, at, l);
                if level > 0 {
                    crate::edit::change_level(&mut p.doc, &mut h, body, at, at, level as i32);
                }
            }
        }
        if let Some(a) = para.align {
            let v = match a {
                kn_model::Align::Right => "TATvalue1",
                kn_model::Align::Center => "TATvalue2",
                kn_model::Align::Justify => "TATvalue3",
                _ => "TATvalue0",
            };
            crate::edit::set_para_props(&mut p.doc, &mut h, body, at, at, &|pp| pp.set_enum("alignment", v));
        }
        let mut off = at;
        for (t, f) in &para.runs {
            let len = t.replace(['\n', '\r'], "\u{2028}").len();
            if *f != RunFmt::default() && len > 0 {
                let f2 = f.clone();
                crate::edit::set_char_props(&mut p.doc, &mut h, body, off, off + len, &|cp| {
                    if f2.bold {
                        cp.set_bool("bold", true);
                    }
                    if f2.italic {
                        cp.set_bool("italic", true);
                    }
                    if f2.underline {
                        cp.set_enum("underline", "kSingleUnderline");
                    }
                    if f2.strike {
                        cp.set_enum("strikethru", "kSingleStrikethru");
                    }
                    if let Some(s) = f2.size {
                        cp.set_f32("font_size", s.clamp(1.0, 500.0));
                    }
                    if let Some(c) = f2.color {
                        cp.push_msg("font_color", kn_model::format::color_msg(c));
                    }
                    if let Some(fnt) = &f2.font {
                        cp.set_str("font_name", &fnt.replace(' ', ""));
                    }
                    if f2.script != 0 {
                        cp.set_enum("superscript", if f2.script > 0 { "kSuperscript" } else { "kSubscript" });
                    }
                });
                if let Some(url) = &f.link {
                    p.add_link(&mut h, body, off, off + len, url);
                }
            }
            off += len;
        }
    }
    // pictures, from the end so offsets stay right
    let width = p.setup().text_width();
    for (i, para) in paras.iter().enumerate().rev() {
        let end = starts[i] + para.text().replace(['\n', '\r'], "\u{2028}").len();
        for (bytes, name) in para.images.iter().rev() {
            let _ = p.insert_image(&mut h, bytes.clone(), name, crate::objects::Placement::Inline { at: end }, width);
        }
    }
    p.doc.end(&mut h);
    p.doc.dirty = true;
    p
}

/// Formatted text from another app, just put into `storage` at byte `at` as
/// `kn_model::richpaste::joined` writes it: its emphasis and links, its headings as the
/// document's own Heading styles, its lists as the Bullet / Numbered list styles with their
/// levels, its alignment.  Body paragraphs keep the style of where they land.  `whole_first`:
/// the first paragraph starts a paragraph of the document (else it joins the line it is in and
/// only its characters are formatted).
pub fn format_pasted(p: &mut Pages, h: &mut History, storage: kn_format::ObjId, at: usize, paras: &[InPara], whole_first: bool) {
    let (_, starts) = kn_model::richpaste::joined(paras);
    let lists = crate::edit::list_styles(&p.doc);
    let bullet = lists.iter().find(|l| l.1 == "Bullet").map(|l| l.0);
    let numbered = lists.iter().find(|l| l.1 == "Numbered").map(|l| l.0);
    for (i, (para, start)) in paras.iter().zip(&starts).enumerate() {
        let at = at + start;
        let mut off = at;
        for (t, f) in &para.runs {
            let len = t.replace(['\n', '\r'], "\u{2028}").len();
            if (f.bold || f.italic || f.underline || f.strike || f.script != 0) && len > 0 {
                crate::edit::set_char_props(&mut p.doc, h, storage, off, off + len, &|cp| {
                    if f.bold {
                        cp.set_bool("bold", true);
                    }
                    if f.italic {
                        cp.set_bool("italic", true);
                    }
                    if f.underline {
                        cp.set_enum("underline", "kSingleUnderline");
                    }
                    if f.strike {
                        cp.set_enum("strikethru", "kSingleStrikethru");
                    }
                    if f.script != 0 {
                        cp.set_enum("superscript", if f.script > 0 { "kSuperscript" } else { "kSubscript" });
                    }
                });
            }
            if let Some(url) = f.link.as_deref().filter(|_| len > 0) {
                p.add_link(h, storage, off, off + len, url);
            }
            off += len;
        }
        if i == 0 && !whole_first {
            continue;
        }
        if para.style != "Body" && !para.style.is_empty() {
            if let Some(s) = crate::edit::para_style_named(&p.doc, &para.style) {
                crate::edit::set_para_style(&mut p.doc, h, storage, at, at, s);
            }
        }
        if let Some((num, level)) = para.list {
            if let Some(l) = if num { numbered } else { bullet } {
                crate::edit::set_list_style(&mut p.doc, h, storage, at, at, Some(l));
                if level > 0 {
                    crate::edit::change_level(&mut p.doc, h, storage, at, at, level as i32);
                }
            }
        }
        if let Some(a) = para.align {
            let v = match a {
                kn_model::Align::Right => "TATvalue1",
                kn_model::Align::Center => "TATvalue2",
                kn_model::Align::Justify => "TATvalue3",
                _ => "TATvalue0",
            };
            crate::edit::set_para_props(&mut p.doc, h, storage, at, at, &|pp| pp.set_enum("alignment", v));
        }
    }
}

/// Plain text: one paragraph per line; form feeds are page breaks.
pub fn from_text(s: &str) -> Vec<InPara> {
    let mut out = Vec::new();
    for page in s.replace("\r\n", "\n").split('\u{c}') {
        for line in page.split('\n') {
            out.push(InPara { style: "Body".into(), runs: vec![(line.to_string(), RunFmt::default())], ..Default::default() });
        }
        if let Some(l) = out.last_mut() {
            l.page_break_after = true;
        }
    }
    if let Some(l) = out.last_mut() {
        l.page_break_after = false;
    }
    out
}

/// Inline Markdown: **bold**, *italic* / _italic_, `code`, [text](url).
fn md_inline(s: &str) -> Vec<(String, RunFmt)> {
    let mut out: Vec<(String, RunFmt)> = Vec::new();
    let mut f = RunFmt::default();
    let mut cur = String::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let flush = |out: &mut Vec<(String, RunFmt)>, cur: &mut String, f: &RunFmt| {
        if !cur.is_empty() {
            out.push((std::mem::take(cur), f.clone()));
        }
    };
    while i < cs.len() {
        let c = cs[i];
        if c == '*' && cs.get(i + 1) == Some(&'*') {
            flush(&mut out, &mut cur, &f);
            f.bold = !f.bold;
            i += 2;
            continue;
        }
        if (c == '*' || c == '_') && !(i > 0 && cs[i - 1].is_alphanumeric() && c == '_') {
            flush(&mut out, &mut cur, &f);
            f.italic = !f.italic;
            i += 1;
            continue;
        }
        if c == '`' {
            flush(&mut out, &mut cur, &f);
            f.font = if f.font.is_some() { None } else { Some("Courier".into()) };
            i += 1;
            continue;
        }
        if c == '[' {
            if let Some(close) = cs[i..].iter().position(|x| *x == ']').map(|p| i + p) {
                if cs.get(close + 1) == Some(&'(') {
                    if let Some(end) = cs[close..].iter().position(|x| *x == ')').map(|p| close + p) {
                        flush(&mut out, &mut cur, &f);
                        let text: String = cs[i + 1..close].iter().collect();
                        let url: String = cs[close + 2..end].iter().collect();
                        out.push((text, RunFmt { link: Some(url), underline: false, ..f.clone() }));
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        cur.push(c);
        i += 1;
    }
    flush(&mut out, &mut cur, &f);
    if out.is_empty() {
        out.push((String::new(), RunFmt::default()));
    }
    out
}

pub fn from_markdown(s: &str) -> Vec<InPara> {
    let mut out: Vec<InPara> = Vec::new();
    let mut para: Option<InPara> = None;
    let flush = |out: &mut Vec<InPara>, para: &mut Option<InPara>| {
        if let Some(p) = para.take() {
            out.push(p);
        }
    };
    for raw in s.replace("\r\n", "\n").lines() {
        let indent = raw.len() - raw.trim_start().len();
        let line = raw.trim();
        if line.is_empty() {
            flush(&mut out, &mut para);
            continue;
        }
        let heading = [("### ", "Heading 3"), ("## ", "Heading 2"), ("# ", "Heading")].iter().find(|(p, _)| line.starts_with(p)).map(|(p, s)| (p.len(), *s));
        if let Some((n, style)) = heading {
            flush(&mut out, &mut para);
            out.push(InPara { style: style.into(), runs: md_inline(&line[n..]), ..Default::default() });
            continue;
        }
        if line == "---" || line == "***" {
            flush(&mut out, &mut para);
            if let Some(l) = out.last_mut() {
                l.page_break_after = true;
            }
            continue;
        }
        let bullet = ["- ", "* ", "+ "].iter().any(|b| line.starts_with(b));
        let num = line.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if bullet || num {
            flush(&mut out, &mut para);
            let rest = if bullet { &line[2..] } else { line.split_once(". ").unwrap().1 };
            out.push(InPara { style: "Body".into(), list: Some((num, (indent / 2) as u32)), runs: md_inline(rest), ..Default::default() });
            continue;
        }
        match para.as_mut() {
            Some(p) => {
                p.runs.push((" ".into(), RunFmt::default()));
                p.runs.extend(md_inline(line));
            }
            None => para = Some(InPara { style: "Body".into(), runs: md_inline(line), ..Default::default() }),
        }
    }
    flush(&mut out, &mut para);
    out
}

fn xml_attr<'a>(n: &roxmltree::Node<'a, '_>, local: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == local).map(|a| a.value())
}

/// Word (.docx): paragraphs with their styles (Title / Heading n), lists, runs (bold, italic,
/// underline, strike, size, colour, font, super/subscript), links, page breaks, tables (as
/// tab-separated lines) and inline pictures.
pub fn from_docx(path: &std::path::Path) -> Result<Vec<InPara>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    from_docx_reader(f)
}

pub fn from_docx_bytes(bytes: &[u8]) -> Result<Vec<InPara>, String> {
    from_docx_reader(std::io::Cursor::new(bytes))
}

fn from_docx_reader<R: std::io::Read + std::io::Seek>(r: R) -> Result<Vec<InPara>, String> {
    let mut z = zip::ZipArchive::new(r).map_err(|e| e.to_string())?;
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut e = z.by_name(name).ok()?;
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut e, &mut b).ok()?;
        Some(b)
    };
    let doc = String::from_utf8(read("word/document.xml").ok_or("not a Word document")?).map_err(|e| e.to_string())?;
    let rels = read("word/_rels/document.xml.rels").and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    let styles = read("word/styles.xml").and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    // relationship id -> (target, external)
    let mut rel_map = std::collections::HashMap::new();
    if let Ok(x) = roxmltree::Document::parse(&rels) {
        for r in x.descendants().filter(|n| n.tag_name().name() == "Relationship") {
            if let (Some(id), Some(t)) = (r.attribute("Id"), r.attribute("Target")) {
                rel_map.insert(id.to_string(), t.to_string());
            }
        }
    }
    // style id -> name (headings by name)
    let mut style_names = std::collections::HashMap::new();
    if let Ok(x) = roxmltree::Document::parse(&styles) {
        for s in x.descendants().filter(|n| n.tag_name().name() == "style") {
            let id = xml_attr(&s, "styleId").unwrap_or("");
            let name = s.children().find(|c| c.tag_name().name() == "name").and_then(|n| xml_attr(&n, "val")).unwrap_or("");
            style_names.insert(id.to_string(), name.to_lowercase());
        }
    }
    let map_style = |id: &str| -> String {
        let n = style_names.get(id).cloned().unwrap_or_else(|| id.to_lowercase());
        match n.as_str() {
            "title" => "Title".into(),
            "subtitle" => "Subtitle".into(),
            "heading 1" | "heading1" | "heading" => "Heading".into(),
            "heading 2" | "heading2" => "Heading 2".into(),
            "heading 3" | "heading3" | "heading 4" | "heading4" => "Heading 3".into(),
            "caption" => "Caption".into(),
            _ => "Body".into(),
        }
    };
    let x = roxmltree::Document::parse(&doc).map_err(|e| e.to_string())?;
    let body = x.descendants().find(|n| n.tag_name().name() == "body").ok_or("no body")?;
    let mut out: Vec<InPara> = Vec::new();
    let mut media: Vec<(String, String)> = Vec::new(); // (paragraph index marker, target)
    let run_fmt = |r: &roxmltree::Node| -> RunFmt {
        let mut f = RunFmt::default();
        if let Some(rpr) = r.children().find(|c| c.tag_name().name() == "rPr") {
            for c in rpr.children() {
                let val = xml_attr(&c, "val");
                let on = val.is_none_or(|v| v != "0" && v != "false" && v != "none");
                match c.tag_name().name() {
                    "b" => f.bold = on,
                    "i" => f.italic = on,
                    "u" => f.underline = on,
                    "strike" | "dstrike" => f.strike = on,
                    "sz" => f.size = val.and_then(|v| v.parse::<f32>().ok()).map(|v| v / 2.0),
                    "color" => {
                        if let Some(v) = val.filter(|v| v.len() == 6) {
                            let h = |i: usize| u8::from_str_radix(&v[i..i + 2], 16).unwrap_or(0) as f32 / 255.0;
                            f.color = Some(kn_model::Color { r: h(0), g: h(2), b: h(4), a: 1.0 });
                        }
                    }
                    "rFonts" => f.font = xml_attr(&c, "ascii").map(str::to_string),
                    "vertAlign" => f.script = match val {
                        Some("superscript") => 1,
                        Some("subscript") => -1,
                        _ => 0,
                    },
                    _ => {}
                }
            }
        }
        f
    };
    fn walk_runs(n: roxmltree::Node, link: Option<String>, out: &mut InPara, run_fmt: &dyn Fn(&roxmltree::Node) -> RunFmt, rel_map: &std::collections::HashMap<String, String>, pics: &mut Vec<String>) {
        for c in n.children() {
            match c.tag_name().name() {
                "r" => {
                    let mut f = run_fmt(&c);
                    f.link = link.clone();
                    let mut t = String::new();
                    for e in c.descendants() {
                        match e.tag_name().name() {
                            "t" => t.push_str(e.text().unwrap_or("")),
                            "tab" => t.push('\t'),
                            "br" => {
                                if xml_attr(&e, "type") == Some("page") {
                                    out.page_break_after = true;
                                } else {
                                    t.push('\n');
                                }
                            }
                            "blip" => {
                                if let Some(id) = e.attributes().find(|a| a.name() == "embed").map(|a| a.value()) {
                                    if let Some(tg) = rel_map.get(id) {
                                        pics.push(tg.clone());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if !t.is_empty() {
                        out.runs.push((t, f));
                    }
                }
                "hyperlink" => {
                    let url = c.attributes().find(|a| a.name() == "id").and_then(|a| rel_map.get(a.value())).cloned();
                    walk_runs(c, url, out, run_fmt, rel_map, pics);
                }
                "ins" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" => walk_runs(c, link.clone(), out, run_fmt, rel_map, pics),
                _ => {}
            }
        }
    }
    let mut para_from = |p: roxmltree::Node, out: &mut Vec<InPara>| {
        let mut ip = InPara { style: "Body".into(), ..Default::default() };
        if let Some(ppr) = p.children().find(|c| c.tag_name().name() == "pPr") {
            for c in ppr.children() {
                match c.tag_name().name() {
                    "pStyle" => ip.style = map_style(xml_attr(&c, "val").unwrap_or("")),
                    "numPr" => {
                        let lvl = c.children().find(|x| x.tag_name().name() == "ilvl").and_then(|x| xml_attr(&x, "val")).and_then(|v| v.parse().ok()).unwrap_or(0);
                        let num_id = c.children().find(|x| x.tag_name().name() == "numId").and_then(|x| xml_attr(&x, "val")).unwrap_or("1");
                        // without numbering.xml details: even ids numbered (a guess), the rest bullets
                        ip.list = Some((num_id != "1" && num_id.parse::<u32>().map(|v| v % 2 == 0).unwrap_or(false), lvl));
                    }
                    "jc" => {
                        ip.align = match xml_attr(&c, "val") {
                            Some("center") => Some(kn_model::Align::Center),
                            Some("right") | Some("end") => Some(kn_model::Align::Right),
                            Some("both") => Some(kn_model::Align::Justify),
                            _ => None,
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut pics = Vec::new();
        walk_runs(p, None, &mut ip, &run_fmt, &rel_map, &mut pics);
        let idx = out.len();
        for pic in pics {
            media.push((idx.to_string(), pic));
        }
        out.push(ip);
    };
    for n in body.children() {
        match n.tag_name().name() {
            "p" => para_from(n, &mut out),
            "tbl" => {
                for tr in n.children().filter(|c| c.tag_name().name() == "tr") {
                    let cells: Vec<String> = tr.children().filter(|c| c.tag_name().name() == "tc").map(|tc| tc.descendants().filter(|e| e.tag_name().name() == "t").filter_map(|e| e.text()).collect::<String>()).collect();
                    out.push(InPara { style: "Body".into(), runs: vec![(cells.join("\t"), RunFmt::default())], ..Default::default() });
                }
            }
            _ => {}
        }
    }
    drop(para_from);
    for (idx, target) in media {
        let name = format!("word/{}", target.trim_start_matches("../").trim_start_matches('/'));
        if let Some(bytes) = read(&name) {
            if let Ok(i) = idx.parse::<usize>() {
                if let Some(p) = out.get_mut(i) {
                    p.images.push((bytes, target.rsplit('/').next().unwrap_or("image.png").to_string()));
                }
            }
        }
    }
    Ok(out)
}

/// Open a .txt / .md / .rtf / .docx / .html file as a new (untitled) document.
/// A font's PostScript-style name as Pages stores it ("Times New Roman" -> "TimesNewRoman").
pub fn ps_name(family: &str) -> String {
    family.replace(' ', "")
}

pub fn import_file(path: &std::path::Path) -> Result<Pages, kn_format::Error> {
    let bytes = std::fs::read(path)?;
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("Document.txt");
    import_bytes(name, &bytes)
}

pub fn import_bytes(name: &str, bytes: &[u8]) -> Result<Pages, kn_format::Error> {
    let ext = std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bad = |e: String| kn_format::Error::Invalid(e);
    if ext == "docx" {
        let w = crate::docx::read_bytes(bytes).map_err(bad)?;
        let mut p = crate::docx::build(&w);
        p.doc.path = None;
        return Ok(p);
    }
    let s = String::from_utf8_lossy(bytes).to_string();
    let paras = match ext.as_str() {
        "md" | "markdown" => from_markdown(&s),
        "rtf" => from_rtf(&s),
        "html" | "htm" => from_html(&s),
        _ => from_text(&s),
    };
    let mut p = build(&paras);
    p.doc.path = None;
    Ok(p)
}
