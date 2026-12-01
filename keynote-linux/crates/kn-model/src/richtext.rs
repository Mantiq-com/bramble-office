//! Formatted text from other apps and files, as plain data: paragraphs (a style by name, a list
//! level, an alignment) of runs (bold, italic, underline…).  The HTML and RTF readers serve both
//! the clipboard (rich text pasted into any suite app: `kn_ui::clipboard::rich`) and Letters'
//! opening of .html / .rtf files.
//!
//! Paragraph styles go by Pages' names: "Body", "Title", "Heading", "Heading 2", "Heading 3".

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunFmt {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub size: Option<f32>,
    pub color: Option<crate::Color>,
    pub font: Option<String>,
    pub script: i8,
    pub link: Option<String>,
    /// 1 all caps, 2 small caps (shown so; the text keeps its own case).
    pub caps: u8,
    /// Extra space after each character (Word's w:spacing), points.
    pub spacing: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct InPara {
    /// Pages paragraph style name ("Body", "Heading"…).
    pub style: String,
    /// Bullet (false) or numbered (true) list, and level.
    pub list: Option<(bool, u32)>,
    pub runs: Vec<(String, RunFmt)>,
    pub page_break_after: bool,
    pub align: Option<crate::Align>,
    /// Pictures (bytes, name) shown in this paragraph.
    pub images: Vec<(Vec<u8>, String)>,
}

impl InPara {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.0.as_str()).collect()
    }
}

/// A small RTF reader: text, paragraphs, line / page breaks, bold, italic, underline,
/// strikethrough, sizes, colours, super/subscript; tables become tab-separated lines.
pub fn from_rtf(s: &str) -> Vec<InPara> {
    #[derive(Clone)]
    struct St {
        f: RunFmt,
        skip: bool,
    }
    let mut out = Vec::new();
    let mut cur = InPara { style: "Body".into(), ..Default::default() };
    let mut stack: Vec<St> = vec![St { f: RunFmt::default(), skip: false }];
    let mut colors: Vec<crate::Color> = Vec::new();
    let mut in_colortbl = false;
    let mut col = (0u8, 0u8, 0u8);
    let b = s.as_bytes();
    let mut i = 0;
    let mut text = String::new();
    let mut uc_skip = 0usize;
    let mut list_level = 0u32;
    macro_rules! push_text {
        () => {
            if !text.is_empty() {
                let f = stack.last().unwrap().f.clone();
                cur.runs.push((std::mem::take(&mut text), f));
            }
        };
    }
    while i < b.len() {
        let c = b[i];
        match c {
            b'{' => {
                push_text!();
                let top = stack.last().cloned().unwrap();
                stack.push(top);
                i += 1;
                // destinations we skip
                let rest = &s[i..];
                if rest.starts_with("\\*") || ["\\fonttbl", "\\stylesheet", "\\info", "\\pict", "\\header", "\\footer", "\\listtable", "\\listoverridetable", "\\generator"].iter().any(|d| rest.starts_with(d)) {
                    stack.last_mut().unwrap().skip = true;
                }
                // a list item's written-out bullet or number: the paragraph is a list item
                if rest.starts_with("\\listtext") {
                    stack.last_mut().unwrap().skip = true;
                    let label = &rest[..rest.find('}').unwrap_or(rest.len())];
                    cur.list = Some((rtf_label_is_number(label), list_level));
                }
                if rest.starts_with("\\colortbl") {
                    in_colortbl = true;
                }
            }
            b'}' => {
                push_text!();
                if stack.len() > 1 {
                    stack.pop();
                }
                in_colortbl = false;
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= b.len() {
                    break;
                }
                let n = b[i];
                if n == b'\'' {
                    if let Some(h) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                        if !stack.last().unwrap().skip && uc_skip == 0 {
                            text.push(if h < 0x80 { h as char } else { char::from_u32(match h { 0x91 => 0x2018, 0x92 => 0x2019, 0x93 => 0x201C, 0x94 => 0x201D, 0x96 => 0x2013, 0x97 => 0x2014, 0x85 => 0x2026, v => v as u32 }).unwrap_or('?') });
                        }
                        uc_skip = uc_skip.saturating_sub(1);
                    }
                    i += 3;
                    continue;
                }
                if !n.is_ascii_alphabetic() {
                    if !stack.last().unwrap().skip && matches!(n, b'\\' | b'{' | b'}') {
                        text.push(n as char);
                    }
                    if n == b'~' && !stack.last().unwrap().skip {
                        text.push('\u{a0}');
                    }
                    i += 1;
                    continue;
                }
                let start = i;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = &s[start..i];
                let nstart = i;
                if i < b.len() && (b[i] == b'-' || b[i].is_ascii_digit()) {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let num: Option<i32> = s[nstart..i].parse().ok();
                if i < b.len() && b[i] == b' ' {
                    i += 1;
                }
                let skip = stack.last().unwrap().skip;
                if in_colortbl {
                    match word {
                        "red" => col.0 = num.unwrap_or(0) as u8,
                        "green" => col.1 = num.unwrap_or(0) as u8,
                        "blue" => {
                            col.2 = num.unwrap_or(0) as u8;
                            colors.push(crate::Color { r: f32::from(col.0) / 255.0, g: f32::from(col.1) / 255.0, b: f32::from(col.2) / 255.0, a: 1.0 });
                        }
                        _ => {}
                    }
                    continue;
                }
                if skip {
                    continue;
                }
                let on = num != Some(0);
                match word {
                    "par" | "row" => {
                        push_text!();
                        out.push(std::mem::replace(&mut cur, InPara { style: "Body".into(), ..Default::default() }));
                    }
                    "line" => text.push('\n'),
                    "tab" | "cell" => text.push('\t'),
                    "page" => {
                        push_text!();
                        cur.page_break_after = true;
                    }
                    "b" => {
                        push_text!();
                        stack.last_mut().unwrap().f.bold = on;
                    }
                    "i" => {
                        push_text!();
                        stack.last_mut().unwrap().f.italic = on;
                    }
                    "ul" => {
                        push_text!();
                        stack.last_mut().unwrap().f.underline = on;
                    }
                    "ulnone" => {
                        push_text!();
                        stack.last_mut().unwrap().f.underline = false;
                    }
                    "strike" => {
                        push_text!();
                        stack.last_mut().unwrap().f.strike = on;
                    }
                    "super" => {
                        push_text!();
                        stack.last_mut().unwrap().f.script = 1;
                    }
                    "sub" => {
                        push_text!();
                        stack.last_mut().unwrap().f.script = -1;
                    }
                    "nosupersub" => {
                        push_text!();
                        stack.last_mut().unwrap().f.script = 0;
                    }
                    "fs" => {
                        push_text!();
                        stack.last_mut().unwrap().f.size = num.map(|n| n as f32 / 2.0);
                    }
                    "cf" => {
                        push_text!();
                        stack.last_mut().unwrap().f.color = num.and_then(|n| colors.get((n as usize).wrapping_sub(1)).copied());
                    }
                    "plain" => {
                        push_text!();
                        stack.last_mut().unwrap().f = RunFmt::default();
                    }
                    "pard" => list_level = 0,
                    "ilvl" => {
                        let level = num.unwrap_or(0).clamp(0, 8) as u32;
                        cur.list = Some((cur.list.is_some_and(|l| l.0), level)).filter(|_| cur.list.is_some());
                        list_level = level;
                    }
                    // a heading (Word and LibreOffice write its outline level)
                    "outlinelevel" => cur.style = heading_style(num.unwrap_or(0).clamp(0, 8) as u8 + 1).into(),
                    "qc" => cur.align = Some(crate::Align::Center),
                    "qr" => cur.align = Some(crate::Align::Right),
                    "qj" => cur.align = Some(crate::Align::Justify),
                    "u" => {
                        if let Some(v) = num {
                            let v = if v < 0 { v + 65536 } else { v } as u32;
                            if let Some(ch) = char::from_u32(v) {
                                text.push(ch);
                            }
                            uc_skip = 1;
                        }
                    }
                    _ => {}
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                let ch = s[i..].chars().next().unwrap();
                if !stack.last().unwrap().skip && !in_colortbl {
                    if uc_skip > 0 && ch == '?' {
                        uc_skip -= 1;
                    } else {
                        text.push(ch);
                    }
                }
                i += ch.len_utf8();
            }
        }
    }
    push_text!();
    if !cur.runs.is_empty() {
        out.push(cur);
    }
    out
}

/// The paragraph style for an HTML heading level (h1 = 1): a page's h1 is its title.
fn heading_style(level: u8) -> &'static str {
    match level {
        0 => "Body",
        1 => "Title",
        2 => "Heading",
        3 => "Heading 2",
        _ => "Heading 3",
    }
}

/// An RTF list label ("1.", "a)", a bullet) is a number: it has a digit or a letter once its
/// control words are taken out.
fn rtf_label_is_number(label: &str) -> bool {
    let b = label.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 1;
            if b.get(i) == Some(&b'\'') {
                i += 3;
                continue;
            }
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            while i < b.len() && (b[i] == b'-' || b[i].is_ascii_digit()) {
                i += 1;
            }
            continue;
        }
        if b[i].is_ascii_alphanumeric() {
            return true;
        }
        i += 1;
    }
    false
}

/// The paragraphs' text, one line each.
pub fn plain_text(paras: &[InPara]) -> String {
    paras.iter().map(|p| p.text()).collect::<Vec<_>>().join("\n")
}

/// Something beyond plain text: a heading, a list, an alignment or a formatted run.
pub fn has_formatting(paras: &[InPara]) -> bool {
    paras.iter().any(|p| (!p.style.is_empty() && p.style != "Body") || p.list.is_some() || p.align.is_some() || p.runs.iter().any(|r| r.1 != RunFmt::default()))
}

/// Pasted text keeps what the writer chose (emphasis, headings, lists, links) and takes the
/// document's own look for the rest: no fonts, sizes or colours from the other app; its first
/// heading level is the document's Heading (a file's is its Title).
pub fn for_paste(mut paras: Vec<InPara>) -> Vec<InPara> {
    for p in &mut paras {
        p.style = match p.style.as_str() {
            "Title" => "Heading",
            "Heading" => "Heading 2",
            "Heading 2" | "Heading 3" => "Heading 3",
            _ => "Body",
        }
        .into();
        p.page_break_after = false;
        p.images.clear();
        for r in &mut p.runs {
            r.1 = RunFmt { bold: r.1.bold, italic: r.1.italic, underline: r.1.underline, strike: r.1.strike, script: r.1.script, link: r.1.link.take(), ..Default::default() };
        }
        // runs alike now are one
        let mut runs: Vec<(String, RunFmt)> = Vec::new();
        for r in p.runs.drain(..) {
            match runs.last_mut() {
                Some(last) if last.1 == r.1 => last.0.push_str(&r.0),
                _ => runs.push(r),
            }
        }
        p.runs = runs;
    }
    paras
}

/// The paragraphs as plain HTML (h1–h4, p, ul / ol, b, i, u, s, sup, sub, a): what `from_html`
/// reads back, for an app with an HTML reader of its own (Notes) given RTF.
pub fn to_html(paras: &[InPara]) -> String {
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "<br>");
    let mut out = String::new();
    // the open lists, outermost first
    let mut lists: Vec<bool> = Vec::new();
    for p in paras {
        let want = p.list.map(|(n, level)| (n, level as usize + 1));
        while lists.len() > want.map_or(0, |w| w.1) || (want.is_some_and(|w| lists.len() == w.1 && lists.last() != Some(&w.0))) {
            out.push_str(if lists.pop() == Some(true) { "</ol>" } else { "</ul>" });
        }
        if let Some((n, depth)) = want {
            while lists.len() < depth {
                lists.push(n);
                out.push_str(if n { "<ol>" } else { "<ul>" });
            }
        }
        let tag = match (p.list.is_some(), p.style.as_str()) {
            (true, _) => "li",
            (_, "Title") => "h1",
            (_, "Heading") => "h2",
            (_, "Heading 2") => "h3",
            (_, "Heading 3") => "h4",
            _ => "p",
        };
        out.push_str(&format!("<{tag}>"));
        for (t, f) in &p.runs {
            let marks: Vec<&str> = [(f.bold, "b"), (f.italic, "i"), (f.underline, "u"), (f.strike, "s"), (f.script > 0, "sup"), (f.script < 0, "sub")].iter().filter(|m| m.0).map(|m| m.1).collect();
            if let Some(l) = &f.link {
                out.push_str(&format!("<a href=\"{}\">", esc(l)));
            }
            marks.iter().for_each(|m| out.push_str(&format!("<{m}>")));
            out.push_str(&esc(t));
            marks.iter().rev().for_each(|m| out.push_str(&format!("</{m}>")));
            if f.link.is_some() {
                out.push_str("</a>");
            }
        }
        out.push_str(&format!("</{tag}>"));
    }
    while let Some(n) = lists.pop() {
        out.push_str(if n { "</ol>" } else { "</ul>" });
    }
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let v = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(v);
    }
    Some(match name {
        "nbsp" => '\u{a0}',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "deg" => '°',
        "euro" => '€',
        "bull" => '•',
        "middot" => '·',
        "times" => '×',
        "eacute" => 'é',
        "egrave" => 'è',
        "ecirc" => 'ê',
        "agrave" => 'à',
        "acirc" => 'â',
        "ccedil" => 'ç',
        "ocirc" => 'ô',
        "ucirc" => 'û',
        "ugrave" => 'ù',
        "icirc" => 'î',
        "iuml" => 'ï',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "auml" => 'ä',
        "szlig" => 'ß',
        "ntilde" => 'ñ',
        _ => return None,
    })
}

/// Text with its character references (&amp; &#233; &eacute;) read.
fn unescape(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match rest[1..].find(';').filter(|e| *e <= 10).and_then(|e| entity(&rest[1..1 + e]).map(|c| (c, e))) {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 2..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// An attribute's value in a tag's inside (`p align="center" style='…'`).
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| from + i) {
        from = i + name.len();
        // a whole attribute name, then =
        if i > 0 && !lower.as_bytes()[i - 1].is_ascii_whitespace() {
            continue;
        }
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        return Some(match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or(""),
            _ => rest.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or(""),
        });
    }
    None
}

/// What a tag's inline CSS says about its text and its paragraph.
fn apply_css(css: &str, f: &mut RunFmt, align: &mut Option<crate::Align>) {
    for decl in css.split(';') {
        let Some((k, v)) = decl.split_once(':') else { continue };
        let v = v.trim().to_ascii_lowercase();
        let v = v.trim_end_matches("!important").trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "font-weight" => f.bold = matches!(v, "bold" | "bolder") || v.parse::<u32>().is_ok_and(|w| w >= 600),
            "font-style" => f.italic = v.starts_with("italic") || v.starts_with("oblique"),
            "text-decoration" | "text-decoration-line" => {
                if v.contains("underline") {
                    f.underline = true;
                }
                if v.contains("line-through") {
                    f.strike = true;
                }
                if v.starts_with("none") {
                    f.underline = false;
                    f.strike = false;
                }
            }
            "vertical-align" => {
                f.script = match v {
                    "super" => 1,
                    "sub" => -1,
                    _ => f.script,
                }
            }
            "text-align" => {
                *align = match v {
                    "center" => Some(crate::Align::Center),
                    "right" | "end" => Some(crate::Align::Right),
                    "justify" => Some(crate::Align::Justify),
                    _ => None,
                }
            }
            _ => {}
        }
    }
}

/// An HTML reader for documents and for what apps put on the clipboard (LibreOffice, Word,
/// browsers, Google Docs): paragraphs, headings, lists and their levels, line breaks, bold /
/// italic / underline / strikethrough / super- and subscript (as tags or inline CSS), links,
/// alignment; table rows become tab-separated lines.
#[allow(unused_assignments)]
pub fn from_html(s: &str) -> Vec<InPara> {
    const BLOCKS: [&str; 22] = ["p", "div", "li", "h1", "h2", "h3", "h4", "h5", "h6", "tr", "blockquote", "pre", "ul", "ol", "table", "dt", "dd", "section", "article", "header", "footer", "body"];
    const VOID: [&str; 9] = ["br", "img", "hr", "meta", "link", "input", "col", "wbr", "area"];
    struct Open {
        name: String,
        f: RunFmt,
        align: Option<crate::Align>,
        style: &'static str,
    }
    let mut out: Vec<InPara> = Vec::new();
    let mut cur = InPara { style: "Body".into(), ..Default::default() };
    let mut f = RunFmt::default();
    let mut align: Option<crate::Align> = None;
    let mut style: &'static str = "Body";
    let mut open: Vec<Open> = Vec::new();
    let mut lists: Vec<bool> = Vec::new();
    // the list item just opened, for its first paragraph
    let mut item: Option<(bool, u32)> = None;
    let mut text = String::new();
    let mut pre = 0usize;
    let mut skip: Option<String> = None;

    fn flush(cur: &mut InPara, text: &mut String, f: &RunFmt, pre: bool) {
        if pre {
            if !text.is_empty() {
                cur.runs.push((std::mem::take(text), f.clone()));
            }
            return;
        }
        let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let lead = text.starts_with(char::is_whitespace) && !cur.runs.is_empty();
        let trail = text.ends_with(char::is_whitespace);
        if !t.is_empty() {
            cur.runs.push((format!("{}{}{}", if lead { " " } else { "" }, t, if trail { " " } else { "" }), f.clone()));
        } else if trail && cur.runs.last().is_some_and(|r| !r.0.ends_with(char::is_whitespace)) {
            // a space alone between two runs
            cur.runs.push((" ".into(), f.clone()));
        }
        text.clear();
    }
    macro_rules! end_para {
        () => {
            flush(&mut cur, &mut text, &f, pre > 0);
            if !cur.runs.is_empty() {
                // (a line's trailing spaces, line break or cell tab aren't text)
                while let Some(last) = cur.runs.last_mut() {
                    let keep = last.0.trim_end_matches([' ', '\t', '\n']).len();
                    last.0.truncate(keep);
                    if keep > 0 {
                        break;
                    }
                    cur.runs.pop();
                }
            }
            if !cur.runs.is_empty() {
                out.push(std::mem::replace(&mut cur, InPara { style: "Body".into(), ..Default::default() }));
                item = None;
            }
        };
    }

    let mut i = 0;
    while i < s.len() {
        if !s[i..].starts_with('<') {
            let next = s[i..].find('<').map(|n| i + n).unwrap_or(s.len());
            if skip.is_none() {
                text.push_str(&unescape(&s[i..next]));
            }
            i = next;
            continue;
        }
        // comments (<!--StartFragment-->), doctype
        if s[i..].starts_with("<!--") {
            i = s[i..].find("-->").map(|e| i + e + 3).unwrap_or(s.len());
            continue;
        }
        let Some(end) = s[i..].find('>').map(|e| i + e) else { break };
        let tag = &s[i + 1..end];
        i = end + 1;
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if let Some(sk) = &skip {
            if closing && *sk == name {
                skip = None;
            }
            continue;
        }
        if name.is_empty() || tag.starts_with('!') || tag.starts_with('?') {
            continue;
        }
        if matches!(name.as_str(), "script" | "style" | "head" | "title") {
            if !closing && !tag.ends_with('/') {
                skip = Some(name);
            }
            continue;
        }
        let block = BLOCKS.contains(&name.as_str());
        if closing {
            if name == "td" || name == "th" {
                flush(&mut cur, &mut text, &f, pre > 0);
                cur.runs.push(("\t".into(), f.clone()));
            }
            // back to the formatting before this element (and any left open inside it)
            if let Some(at) = open.iter().rposition(|o| o.name == name) {
                if block {
                    end_para!();
                } else {
                    flush(&mut cur, &mut text, &f, pre > 0);
                }
                for o in open.drain(at..).rev() {
                    match o.name.as_str() {
                        "ul" | "ol" => {
                            lists.pop();
                        }
                        "pre" => pre = pre.saturating_sub(1),
                        "li" => item = None,
                        _ => {}
                    }
                    f = o.f;
                    align = o.align;
                    style = o.style;
                }
            } else if block {
                end_para!();
            }
            continue;
        }
        if name == "br" {
            text.push('\n');
            // (a line break is kept through the whitespace folding)
            flush(&mut cur, &mut text, &f, true);
            continue;
        }
        if VOID.contains(&name.as_str()) {
            continue;
        }
        if block {
            end_para!();
            // a paragraph can't hold another: an unclosed <p> or <li> ends here
            if matches!(name.as_str(), "p" | "li") {
                if let Some(at) = open.iter().rposition(|o| o.name == name) {
                    if !open[at..].iter().any(|o| matches!(o.name.as_str(), "ul" | "ol" | "table")) {
                        for o in open.drain(at..).rev() {
                            f = o.f;
                            align = o.align;
                            style = o.style;
                        }
                    }
                }
            }
        } else {
            flush(&mut cur, &mut text, &f, pre > 0);
        }
        open.push(Open { name: name.clone(), f: f.clone(), align, style });
        match name.as_str() {
            "b" | "strong" => f.bold = true,
            "i" | "em" | "cite" | "var" => f.italic = true,
            "u" | "ins" => f.underline = true,
            "s" | "strike" | "del" => f.strike = true,
            "sup" => f.script = 1,
            "sub" => f.script = -1,
            "a" => f.link = attr(tag, "href").map(unescape).filter(|h| !h.is_empty() && !h.starts_with('#')),
            "ul" => lists.push(false),
            "ol" => lists.push(true),
            "li" => item = lists.last().map(|n| (*n, lists.len().saturating_sub(1) as u32)),
            "pre" => pre += 1,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => style = heading_style(name.as_bytes()[1] - b'0'),
            "center" => align = Some(crate::Align::Center),
            _ => {}
        }
        if block {
            match attr(tag, "align").map(|a| a.to_ascii_lowercase()).as_deref() {
                Some("center") => align = Some(crate::Align::Center),
                Some("right") => align = Some(crate::Align::Right),
                Some("justify") => align = Some(crate::Align::Justify),
                _ => {}
            }
        }
        if let Some(css) = attr(tag, "style") {
            apply_css(&unescape(css), &mut f, &mut align);
        }
        if cur.runs.is_empty() {
            cur.style = style.into();
            cur.align = align;
            cur.list = item;
        }
    }
    end_para!();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(p: &[InPara]) -> Vec<(String, Option<(bool, u32)>, String)> {
        p.iter()
            .map(|p| {
                let runs: String = p.runs.iter().map(|(t, f)| format!("[{}{}{}{}{}]", if f.bold { "b" } else { "" }, if f.italic { "i" } else { "" }, if f.underline { "u" } else { "" }, if f.strike { "s" } else { "" }, t)).collect();
                (p.style.clone(), p.list, runs)
            })
            .collect()
    }

    // what LibreOffice Writer puts on the clipboard as text/html (26.8, shortened)
    const WRITER: &str = "<!DOCTYPE html>\n<html>\n<head>\n\t<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\"/>\n\t<title></title>\n\t<meta name=\"generator\" content=\"LibreOffice 26.8.1.1 (Linux)\"/>\n\t<style type=\"text/css\">\n\t\t@page { size: 8.5in 11in; margin: 0.79in }\n\t\tp { line-height: 115%; margin-bottom: 0.1in; background: transparent }\n\t\th1 { margin-bottom: 0.08in; background: transparent; page-break-after: avoid }\n\t</style>\n</head>\n<body lang=\"en-CA\" link=\"#000080\" vlink=\"#800000\" dir=\"ltr\"><h1 class=\"western\">A\nheading</h1>\n<p>Plain, <b>bold</b>, <i>italic</i> <u>under</u> and <b><i>both</i></b>\ntext &amp; more.</p>\n<ul>\n\t<li><p>First item</p></li>\n\t<li><p>Second <font color=\"#c9211e\"><b>item</b></font></p>\n\t<ol>\n\t\t<li><p>Inner</p></li>\n\t</ol></li>\n</ul>\n<p align=\"center\"><br/>\n</p>\n</body>\n</html>";

    #[test]
    fn html_from_libreoffice() {
        let p = from_html(WRITER);
        assert_eq!(
            shape(&p),
            [
                ("Title".to_string(), None, "[A heading]".to_string()),
                ("Body".to_string(), None, "[Plain, ][bbold][, ][iitalic][ ][uunder][ and ][biboth][ text & more.]".to_string()),
                ("Body".to_string(), Some((false, 0)), "[First item]".to_string()),
                ("Body".to_string(), Some((false, 0)), "[Second ][bitem]".to_string()),
                ("Body".to_string(), Some((true, 1)), "[Inner]".to_string()),
            ]
        );
        assert!(has_formatting(&p));
        // written as plain HTML and read again: the same
        assert_eq!(shape(&from_html(&to_html(&p))), shape(&p));
        // pasted: the first heading level is the document's Heading
        let pasted = for_paste(p);
        assert_eq!(pasted[0].style, "Heading");
        assert_eq!(plain_text(&pasted), "A heading\nPlain, bold, italic under and both text & more.\nFirst item\nSecond item\nInner");
    }

    #[test]
    fn html_from_browsers_and_google_docs() {
        // Chrome: a fragment with inline CSS; Google Docs: everything inside a <b> that isn't bold
        let chrome = "<meta charset='utf-8'><!--StartFragment--><span style=\"font-weight: 700; color: rgb(0,0,0);\">Bold</span><span style=\"font-style: italic\"> slanted</span> <a href=\"https://example.org/a?b=1&amp;c=2\">link</a><!--EndFragment-->";
        let p = from_html(chrome);
        assert_eq!(shape(&p), [("Body".to_string(), None, "[bBold][i slanted][ ][link]".to_string())]);
        assert_eq!(p[0].runs[3].1.link.as_deref(), Some("https://example.org/a?b=1&c=2"));
        let docs = "<b style=\"font-weight:normal;\" id=\"docs-internal-guid-1\"><h2 dir=\"ltr\"><span style=\"font-weight:400\">Section</span></h2><p dir=\"ltr\"><span style=\"font-weight:700;text-decoration:underline\">Strong</span><span style=\"font-weight:400;\"> plain </span><span style=\"text-decoration:line-through\">gone</span></p></b>";
        assert_eq!(shape(&from_html(docs)), [("Heading".to_string(), None, "[Section]".to_string()), ("Body".to_string(), None, "[buStrong][ plain ][sgone]".to_string())]);
        // plain text in HTML clothes has no formatting
        assert!(!has_formatting(&from_html("<html><body><p>one</p><p>two&nbsp;three</p></body></html>")));
        // line breaks, unclosed paragraphs, a table's rows
        let p = from_html("<p>a<br>b<p>c<table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>");
        assert_eq!(p.iter().map(|p| p.text()).collect::<Vec<_>>(), ["a\nb", "c", "1\t2", "3\t4"]);
    }

    #[test]
    fn rtf_runs_lists_and_headings() {
        let rtf = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Liberation Serif;}}{\colortbl;\red0\green0\blue0;}{\stylesheet{\s1\outlinelevel0 Heading 1;}}\pard\plain\s1\outlinelevel0\b\fs36 A heading\par \pard\plain Plain, {\b bold}, {\i italic} and {\b\i both}.\par \pard\plain{\listtext\pard\plain 舦\'95\tab}\ilvl0 First\par \pard\plain{\listtext\pard\plain 1.\tab}\ilvl1 Inner\par }";
        let p = for_paste(from_rtf(rtf));
        assert_eq!(
            shape(&p),
            [
                ("Heading".to_string(), None, "[bA heading]".to_string()),
                ("Body".to_string(), None, "[Plain, ][bbold][, ][iitalic][ and ][biboth][.]".to_string()),
                ("Body".to_string(), Some((false, 0)), "[First]".to_string()),
                ("Body".to_string(), Some((true, 1)), "[Inner]".to_string()),
            ]
        );
    }
}
