//! Custom themes: a small CSS-like file of settings that restyles the interface (colours,
//! shapes, spacing, icons) on top of the light / dark appearance and the colour theme.
//!
//! ```css
//! /* My Theme */
//! :root  { --button-shape: rounded; --button-radius: 8; --icon-color: accent; }
//! @light { --toolbar-bg: #ffffff; --panel-bg: tint(accent, 4%); }
//! @dark  { --toolbar-bg: #1c1c1e; }
//! ```
//!
//! `:root` applies in both modes, `@light` / `@dark` only in theirs (and win over `:root`).
//! Anything a theme leaves out keeps the built-in look. Colours may follow the colour theme:
//! `accent` is its main colour, `default` the built-in value of that setting, and `mix(a, b,
//! 30%)`, `tint(accent, 8%)` (a wash of a colour over the built-in one) and `alpha(c, 50%)`
//! combine them, so one theme suits every colour theme.
//!
//! Themes live in `~/.config/bramble-office/themes/` (imported files are copied there); each app
//! remembers its own choice (`selected-<app>.txt` beside them), as each app keeps its own look.

use egui::Color32;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

/// A setting a theme can change: its name, kind and what it does (the guide lists these).
pub struct Setting {
    pub key: &'static str,
    pub kind: Kind,
    pub help: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Color,
    Number,
    /// Two numbers (horizontal, vertical), or one for both.
    Pair,
    Word(&'static [&'static str]),
}

pub const SETTINGS: &[Setting] = &[
    // colours
    Setting { key: "accent", kind: Kind::Color, help: "Highlight colour: selections, chosen tabs, switches, default buttons (left out: the colour theme's)" },
    Setting { key: "toolbar-bg", kind: Kind::Color, help: "The toolbar along the top" },
    Setting { key: "sidebar-bg", kind: Kind::Color, help: "Side lists (slides, sheets, pages, folders)" },
    Setting { key: "panel-bg", kind: Kind::Color, help: "The inspector and other panels, dialogs and popovers" },
    Setting { key: "canvas-bg", kind: Kind::Color, help: "The area around the page, slide or sheet" },
    Setting { key: "control-bg", kind: Kind::Color, help: "Buttons, text fields and pop-up menus" },
    Setting { key: "control-hover-bg", kind: Kind::Color, help: "A button or menu item under the pointer" },
    Setting { key: "control-selected-bg", kind: Kind::Color, help: "A toolbar button that's switched on (Format, Document…)" },
    Setting { key: "control-border", kind: Kind::Color, help: "The outline of buttons and fields" },
    Setting { key: "control-selected-bg", kind: Kind::Color, help: "A toolbar button that is switched on (Format, Document…)" },
    Setting { key: "disabled", kind: Kind::Color, help: "Icons and labels of buttons that can't be used right now" },
    Setting { key: "tab-bar-bg", kind: Kind::Color, help: "The bar of document tabs (and Values' sheet tabs)" },
    Setting { key: "tab-active-bg", kind: Kind::Color, help: "The chosen document tab" },
    Setting { key: "toolbar-button-bg", kind: Kind::Color, help: "The background behind toolbar buttons" },
    Setting { key: "toolbar-button-border", kind: Kind::Color, help: "The outline of toolbar buttons (transparent: none)" },
    Setting { key: "text", kind: Kind::Color, help: "Interface text" },
    Setting { key: "text-dim", kind: Kind::Color, help: "Secondary text: labels, hints, toolbar captions" },
    Setting { key: "icon-color", kind: Kind::Color, help: "Toolbar and panel icons" },
    Setting { key: "separator", kind: Kind::Color, help: "Dividing lines between areas" },
    Setting { key: "selection-text", kind: Kind::Color, help: "Text on the highlight colour" },
    Setting { key: "page-border", kind: Kind::Color, help: "The line around the page (with page-edge: border)" },
    // shapes
    Setting { key: "button-shape", kind: Kind::Word(&["pill", "rounded", "square"]), help: "Toolbar buttons: pill (round ends), rounded (rounded square, see button-radius) or square" },
    Setting { key: "button-radius", kind: Kind::Number, help: "Corner radius of toolbar buttons when button-shape is rounded (points)" },
    Setting { key: "control-radius", kind: Kind::Number, help: "Corner radius of buttons, fields and pop-up menus (points; 6 built in)" },
    Setting { key: "window-radius", kind: Kind::Number, help: "Corner radius of popovers and dialogs (points; 10 built in)" },
    Setting { key: "border-width", kind: Kind::Number, help: "Thickness of control outlines (points; 0 for none)" },
    Setting { key: "page-edge", kind: Kind::Word(&["border", "shadow", "none"]), help: "How the page stands out from the area around it" },
    // spacing
    Setting { key: "density", kind: Kind::Word(&["compact", "comfortable", "roomy"]), help: "All spacing at once: compact (tighter), comfortable (built in) or roomy" },
    Setting { key: "button-padding", kind: Kind::Pair, help: "Space inside buttons: horizontal and vertical (points; 10 4 built in)" },
    Setting { key: "item-spacing", kind: Kind::Pair, help: "Space between controls: horizontal and vertical (points; 8 6 built in)" },
    Setting { key: "control-height", kind: Kind::Number, help: "Height of buttons, fields and rows (points; 24 built in)" },
    Setting { key: "toolbar-labels", kind: Kind::Word(&["show", "hide"]), help: "Captions under toolbar buttons" },
];

#[derive(Default, Clone)]
struct Parsed {
    name: String,
    path: PathBuf,
    common: HashMap<String, String>,
    light: HashMap<String, String>,
    dark: HashMap<String, String>,
}

static ACTIVE: RwLock<Option<Parsed>> = RwLock::new(None);
/// Resolved colours by (key, light, accent, base): cleared when the theme changes.
static CACHE: Mutex<Option<HashMap<(String, bool, u32, u32), Color32>>> = Mutex::new(None);
/// The active file's modification time, checked by `tick`.
static SEEN: Mutex<Option<(PathBuf, std::time::SystemTime, f64)>> = Mutex::new(None);
/// Problems found in the active theme (shown under the picker).
static PROBLEMS: RwLock<Vec<String>> = RwLock::new(Vec::new());
thread_local! {
    static RESOLVING_ACCENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(not(target_arch = "wasm32"))]
static GUIDE_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The note shown after an import or a failed one.
static NOTE: RwLock<String> = RwLock::new(String::new());

/// Whether a custom theme is in use.
pub fn active() -> bool {
    ACTIVE.read().is_ok_and(|a| a.is_some())
}

/// The active theme's name ("" when none).
pub fn name() -> String {
    ACTIVE.read().ok().and_then(|a| a.as_ref().map(|p| p.name.clone())).unwrap_or_default()
}

fn raw(key: &str) -> Option<String> {
    let a = ACTIVE.read().ok()?;
    let p = a.as_ref()?;
    let mode = if crate::theme::is_light() { &p.light } else { &p.dark };
    mode.get(key).or_else(|| p.common.get(key)).cloned()
}

/// The theme's colour for `key`, else `base` (the built-in one).
pub fn color(key: &str, base: Color32) -> Color32 {
    if !active() {
        return base;
    }
    let ck = (key.to_string(), crate::theme::is_light(), crate::theme::base_accent().to_array().iter().fold(0u32, |a, b| a << 8 | u32::from(*b)), u32::from_be_bytes(base.to_array()));
    if let Ok(mut c) = CACHE.lock() {
        if let Some(v) = c.get_or_insert_with(HashMap::new).get(&ck) {
            return *v;
        }
    }
    // (`accent` in a value is the theme's own accent when it sets one; in --accent itself, the
    // colour theme's)
    RESOLVING_ACCENT.with(|r| r.set(key == "accent"));
    let v = raw(key).and_then(|s| parse_color(&s, base).ok()).unwrap_or(base);
    RESOLVING_ACCENT.with(|r| r.set(false));
    if let Ok(mut c) = CACHE.lock() {
        c.get_or_insert_with(HashMap::new).insert(ck, v);
    }
    v
}

/// Whether the theme sets `key` (in the current mode).
pub fn has(key: &str) -> bool {
    raw(key).is_some()
}

/// The theme's number for `key`, else `base`.
pub fn number(key: &str, base: f32) -> f32 {
    raw(key).and_then(|s| parse_number(&s)).unwrap_or(base)
}

/// The theme's pair for `key` (one number: both), else `base`.
pub fn pair(key: &str, base: egui::Vec2) -> egui::Vec2 {
    raw(key).and_then(|s| parse_pair(&s)).unwrap_or(base)
}

/// The theme's word for `key` (lower case), if it sets one.
pub fn word(key: &str) -> Option<String> {
    raw(key).map(|s| s.trim().trim_matches('"').to_lowercase())
}

/// How much `density` scales spacing: compact 0.75, comfortable 1, roomy 1.3.
pub fn density() -> f32 {
    match word("density").as_deref() {
        Some("compact") => 0.75,
        Some("roomy") => 1.3,
        _ => 1.0,
    }
}

/// A toolbar button capsule's corner radius for its height `h`: a pill's half height unless the
/// theme asks for rounded or square buttons.
pub fn button_radius(h: f32) -> f32 {
    match word("button-shape").as_deref() {
        Some("square") => 0.0,
        Some("rounded") => number("button-radius", 8.0).clamp(0.0, h / 2.0),
        _ => h / 2.0,
    }
}

/// Paints what parts the page (slide, sheet) from the area around it: the app's own `builtin`
/// shadow, or the theme's page-edge (a soft shadow, a border line, or nothing). Before the page.
pub fn page_edge(p: &egui::Painter, r: egui::Rect, builtin: egui::Shadow) {
    match word("page-edge").as_deref() {
        Some("none") => {}
        Some("shadow") => {
            p.add(egui::Shadow { offset: [0, 2], blur: 18, spread: 0, color: Color32::from_black_alpha(if crate::theme::is_light() { 38 } else { 90 }) }.as_shape(r, 0.0));
        }
        Some("border") => {
            let c = color("page-border", if crate::theme::is_light() { Color32::from_gray(0xc8) } else { Color32::from_gray(0x50) });
            p.rect_stroke(r, 0.0, egui::Stroke::new(number("border-width", 1.0).max(0.5), c), egui::StrokeKind::Outside);
        }
        _ => {
            p.add(builtin.as_shape(r, 0.0));
        }
    }
}

// ---- reading a theme file --------------------------------------------------------------------

/// Reads a theme: its settings and the problems found (unknown settings, bad values). An error
/// only when nothing at all could be read.
pub fn parse(text: &str, path: &Path) -> Result<(ParsedTheme, Vec<String>), String> {
    let mut p = Parsed { path: path.to_path_buf(), ..Default::default() };
    let mut problems = Vec::new();
    // comments out, line numbers kept
    let mut clean = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '/' && it.peek() == Some(&'*') {
            it.next();
            let mut prev = ' ';
            for d in it.by_ref() {
                if d == '\n' {
                    clean.push('\n');
                }
                if prev == '*' && d == '/' {
                    break;
                }
                prev = d;
            }
            continue;
        }
        clean.push(c);
    }
    let mut section = 0; // 0 :root / top level, 1 light, 2 dark
    let mut depth = 0;
    let mut count = 0;
    for (n, line) in clean.lines().enumerate() {
        let ln = n + 1;
        let mut rest = line.trim();
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('}') {
                depth = (depth - 1).max(0);
                if depth == 0 {
                    section = 0;
                }
                rest = r.trim_start();
                continue;
            }
            if let Some(i) = rest.find('{') {
                let head = rest[..i].trim().to_lowercase();
                section = match head.as_str() {
                    "@light" | "@media light" | ".light" => 1,
                    "@dark" | "@media dark" | ".dark" => 2,
                    ":root" | "*" | "" => 0,
                    h => {
                        problems.push(format!("line {ln}: “{h}” isn't a section (use :root, @light or @dark)"));
                        0
                    }
                };
                depth += 1;
                rest = rest[i + 1..].trim_start();
                continue;
            }
            let (decl, after) = match rest.find(|c| c == ';' || c == '}') {
                Some(i) if rest.as_bytes()[i] == b';' => (&rest[..i], &rest[i + 1..]),
                Some(i) => (&rest[..i], &rest[i..]),
                None => (rest, ""),
            };
            rest = after.trim_start();
            let decl = decl.trim();
            if decl.is_empty() {
                continue;
            }
            let Some((k, v)) = decl.split_once(':') else {
                problems.push(format!("line {ln}: “{decl}” needs a colon (--setting: value;)"));
                continue;
            };
            let key = k.trim().trim_start_matches("--").to_lowercase();
            let val = v.trim().to_string();
            if key == "name" {
                p.name = val.trim_matches('"').to_string();
                continue;
            }
            let Some(s) = SETTINGS.iter().find(|s| s.key == key) else {
                let near = SETTINGS.iter().min_by_key(|s| distance(s.key, &key)).filter(|s| distance(s.key, &key) <= 3).map(|s| format!(" (did you mean “{}”?)", s.key)).unwrap_or_default();
                problems.push(format!("line {ln}: “{key}” isn't a setting{near}"));
                continue;
            };
            if let Err(e) = check(s.kind, &val) {
                problems.push(format!("line {ln}: {key}: {e}"));
                continue;
            }
            count += 1;
            match section {
                1 => p.light.insert(key, val),
                2 => p.dark.insert(key, val),
                _ => p.common.insert(key, val),
            };
        }
    }
    if count == 0 && !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    if p.name.is_empty() {
        p.name = path.file_stem().map(|s| s.to_string_lossy().replace(['-', '_'], " ")).unwrap_or_else(|| "Custom".into());
    }
    Ok((ParsedTheme(p), problems))
}

/// A theme as read by [`parse`].
pub struct ParsedTheme(Parsed);

impl ParsedTheme {
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// The value it gives `key` in light (`light`) or dark mode.
    pub fn get(&self, key: &str, light: bool) -> Option<&str> {
        let m = if light { &self.0.light } else { &self.0.dark };
        m.get(key).or_else(|| self.0.common.get(key)).map(String::as_str)
    }
}

fn check(kind: Kind, v: &str) -> Result<(), String> {
    match kind {
        Kind::Color => parse_color(v, Color32::GRAY).map(|_| ()),
        Kind::Number => parse_number(v).map(|_| ()).ok_or_else(|| format!("“{v}” isn't a number")),
        Kind::Pair => parse_pair(v).map(|_| ()).ok_or_else(|| format!("“{v}” isn't one or two numbers")),
        Kind::Word(ok) => {
            let w = v.trim().trim_matches('"').to_lowercase();
            if ok.contains(&w.as_str()) { Ok(()) } else { Err(format!("“{v}” isn't one of {}", ok.join(", "))) }
        }
    }
}

fn parse_number(s: &str) -> Option<f32> {
    s.trim().trim_end_matches("px").trim_end_matches("pt").trim().parse().ok().filter(|v: &f32| v.is_finite() && *v >= 0.0 && *v <= 200.0)
}

fn parse_pair(s: &str) -> Option<egui::Vec2> {
    let v: Vec<f32> = s.split(|c: char| c.is_whitespace() || c == ',').filter(|p| !p.is_empty()).map(parse_number).collect::<Option<_>>()?;
    match v.as_slice() {
        [a] => Some(egui::vec2(*a, *a)),
        [a, b] => Some(egui::vec2(*a, *b)),
        _ => None,
    }
}

/// A colour: #rgb, #rrggbb, #rrggbbaa, rgb(r, g, b), rgba(r, g, b, a), a name (white, black,
/// transparent, orange…), `accent`, `default` (`base`), or mix / tint / alpha of those.
pub fn parse_color(s: &str, base: Color32) -> Result<Color32, String> {
    let s = s.trim();
    let low = s.to_lowercase();
    if let Some(h) = low.strip_prefix('#') {
        let d: Vec<u8> = h.chars().map(|c| c.to_digit(16).map(|v| v as u8)).collect::<Option<_>>().ok_or_else(|| format!("“{s}” isn't a hex colour"))?;
        return match d.len() {
            3 => Ok(Color32::from_rgb(d[0] * 17, d[1] * 17, d[2] * 17)),
            6 => Ok(Color32::from_rgb(d[0] << 4 | d[1], d[2] << 4 | d[3], d[4] << 4 | d[5])),
            8 => Ok(Color32::from_rgba_unmultiplied(d[0] << 4 | d[1], d[2] << 4 | d[3], d[4] << 4 | d[5], d[6] << 4 | d[7])),
            _ => Err(format!("“{s}” isn't a hex colour (#rgb or #rrggbb)")),
        };
    }
    if let Some((f, args)) = low.split_once('(') {
        let args = args.strip_suffix(')').ok_or_else(|| format!("“{s}” is missing a closing bracket"))?;
        let parts = split_args(args);
        let pct = |a: &str| -> Result<f32, String> {
            let a = a.trim();
            let v: f32 = a.trim_end_matches('%').trim().parse().map_err(|_| format!("“{a}” isn't a percentage"))?;
            Ok((if a.ends_with('%') { v / 100.0 } else if v > 1.0 { v / 100.0 } else { v }).clamp(0.0, 1.0))
        };
        return match (f.trim(), parts.as_slice()) {
            ("rgb", [r, g, b]) | ("rgba", [r, g, b]) => Ok(Color32::from_rgb(byte(r)?, byte(g)?, byte(b)?)),
            ("rgba", [r, g, b, a]) | ("rgb", [r, g, b, a]) => Ok(Color32::from_rgba_unmultiplied(byte(r)?, byte(g)?, byte(b)?, (pct(a)? * 255.0).round() as u8)),
            ("mix", [a, b, p]) => Ok(mix(parse_color(a, base)?, parse_color(b, base)?, pct(p)?)),
            ("mix", [a, b]) => Ok(mix(parse_color(a, base)?, parse_color(b, base)?, 0.5)),
            ("tint", [c, p]) => Ok(mix(base, parse_color(c, base)?, pct(p)?)),
            ("alpha", [c, p]) => {
                let c = parse_color(c, base)?;
                Ok(Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (pct(p)? * 255.0).round() as u8))
            }
            _ => Err(format!("“{s}”: use rgb(r, g, b), rgba(r, g, b, a), mix(a, b, 50%), tint(colour, 10%) or alpha(colour, 50%)")),
        };
    }
    Ok(match low.as_str() {
        "accent" if RESOLVING_ACCENT.with(|r| r.get()) || !has("accent") => crate::theme::base_accent(),
        "accent" => crate::theme::ACCENT(),
        "default" | "inherit" => base,
        "transparent" | "none" => Color32::TRANSPARENT,
        "white" => Color32::WHITE,
        "black" => Color32::BLACK,
        "gray" | "grey" => Color32::from_gray(128),
        "lightgray" | "lightgrey" => Color32::from_gray(211),
        "darkgray" | "darkgrey" => Color32::from_gray(64),
        "red" => Color32::from_rgb(0xff, 0x3b, 0x30),
        "orange" => Color32::from_rgb(0xff, 0x95, 0x00),
        "yellow" => Color32::from_rgb(0xff, 0xcc, 0x00),
        "green" => Color32::from_rgb(0x34, 0xc7, 0x59),
        "teal" => Color32::from_rgb(0x30, 0xb0, 0xc7),
        "blue" => Color32::from_rgb(0x00, 0x7a, 0xff),
        "indigo" => Color32::from_rgb(0x58, 0x56, 0xd6),
        "purple" => Color32::from_rgb(0xaf, 0x52, 0xde),
        "pink" => Color32::from_rgb(0xff, 0x2d, 0x55),
        "brown" => Color32::from_rgb(0xa2, 0x84, 0x5e),
        _ => return Err(format!("“{s}” isn't a colour (#ff9500, rgb(255, 149, 0), orange, accent, default…)")),
    })
}

fn split_args(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out.into_iter().map(str::trim).filter(|a| !a.is_empty()).collect()
}

fn byte(s: &str) -> Result<u8, String> {
    s.trim().parse::<f32>().map(|v| v.clamp(0.0, 255.0).round() as u8).map_err(|_| format!("“{s}” isn't 0–255"))
}

/// `a` moved `t` (0..1) of the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(ar, br), m(ag, bg), m(ab, bb), m(aa, ba))
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j] + usize::from(ca != *cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

// ---- themes on disk --------------------------------------------------------------------------

/// The suite's themes folder (`~/.config/bramble-office/themes`, %APPDATA% on Windows).
pub fn themes_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|x| !x.is_empty()).map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).unwrap_or_default();
    base.join("bramble-office").join("themes")
}

/// The example themes that come with the suite, one in each app's colour as iOS's: Letters'
/// orange, Keydeck's blue, Values' green, Notes' yellow (file name, text).
pub const EXAMPLES: [(&str, &str); 4] = [
    ("iOS Orange.css", include_str!("../data/themes/ios-orange.css")),
    ("iOS Blue.css", include_str!("../data/themes/ios-blue.css")),
    ("iOS Green.css", include_str!("../data/themes/ios-green.css")),
    ("iOS Yellow.css", include_str!("../data/themes/ios-yellow.css")),
];

/// Puts the example themes in the themes folder once (a theme deleted there stays deleted; one
/// edited keeps the edits), so every app lists them to choose and to copy from.
pub fn install_examples(dir: &Path) {
    let mark = dir.join(".examples-v1");
    if mark.exists() {
        return;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    for (file, text) in EXAMPLES {
        let p = dir.join(file);
        if !p.exists() {
            let _ = std::fs::write(&p, text);
        }
    }
    let _ = std::fs::write(mark, "The example themes were put here once; delete any you don't want.\n");
}

/// The themes in the folder: (name, path), by name (the examples put there first).
pub fn list() -> Vec<(String, PathBuf)> {
    install_examples(&themes_dir());
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(themes_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "css" || e == "bramble-theme"))
        .filter_map(|p| {
            let t = std::fs::read_to_string(&p).ok()?;
            let name = parse(&t, &p).map(|(t, _)| t.name().to_string()).unwrap_or_else(|_| p.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            Some((name, p))
        })
        .collect();
    v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    v
}

fn selected_file(app: &str) -> PathBuf {
    themes_dir().join(format!("selected-{app}.txt"))
}

/// Use the theme at `path` (None: the built-in look) for `app`, remembered for next time.
pub fn select(app: &str, path: Option<&Path>) -> Result<(), String> {
    match path {
        Some(p) => {
            load(p)?;
            let _ = std::fs::create_dir_all(themes_dir());
            std::fs::write(selected_file(app), p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        }
        None => {
            clear();
            let _ = std::fs::remove_file(selected_file(app));
        }
    }
    Ok(())
}

/// At launch: the theme `app` used last, if any (call before the appearance is applied).
#[cfg(not(target_arch = "wasm32"))]
pub fn startup(app: &str) {
    if let Ok(p) = std::fs::read_to_string(selected_file(app)) {
        let p = PathBuf::from(p.trim());
        if p.exists() {
            let _ = load(&p);
        }
    }
}

fn load(path: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (t, problems) = parse(&text, path)?;
    if let Ok(mut a) = ACTIVE.write() {
        *a = Some(t.0);
    }
    if let Ok(mut p) = PROBLEMS.write() {
        *p = problems;
    }
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
    if let Ok(mut s) = SEEN.lock() {
        *s = std::fs::metadata(path).and_then(|m| m.modified()).ok().map(|t| (path.to_path_buf(), t, 0.0));
    }
    Ok(())
}

fn clear() {
    if let Ok(mut a) = ACTIVE.write() {
        *a = None;
    }
    if let Ok(mut p) = PROBLEMS.write() {
        p.clear();
    }
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
    if let Ok(mut s) = SEEN.lock() {
        *s = None;
    }
}

/// For a front end's own Theme picker (Android's settings): the choices as [path, name], None
/// first (path ""), and the path in use ("" for none).
pub fn picker() -> (Vec<(String, String)>, String) {
    let mut v = vec![(String::new(), "None".to_string())];
    v.extend(list().into_iter().map(|(n, p)| (p.to_string_lossy().into_owned(), n)));
    let current = ACTIVE.read().ok().and_then(|a| a.as_ref().map(|p| p.path.to_string_lossy().into_owned())).unwrap_or_default();
    (v, current)
}

/// What a front end drawing its own toolbar and page (Android's Flutter apps) needs of the theme
/// beyond the palette: the icons' colour (null: the app's own), the toolbar buttons' own look when the theme restyles
/// them (as capsule::shapes: fill, outline, its width, corner radius for a 40 pt button, or
/// null), a switched-on button's and a hovered one's wash, and the page's edge (border, shadow,
/// none or "" for the app's own) with the border's colour. Colours as 0xAARRGGBB.
pub fn front_end() -> serde_json::Value {
    let c = |c: Color32| {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        (u32::from(a) << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
    };
    let light = crate::theme::is_light();
    let buttons = crate::capsule::custom().then(|| {
        serde_json::json!({
            "fill": c(color("toolbar-button-bg", if light { crate::theme::tint(Color32::from_gray(247)) } else { crate::theme::gray(0x36) })),
            "line": c(color("toolbar-button-border", if light { crate::theme::tint(Color32::from_gray(0xd2)) } else { Color32::from_white_alpha(34) })),
            "width": number("border-width", 1.0),
            "radius": button_radius(40.0),
        })
    });
    serde_json::json!({
        "icon": if has("icon-color") { Some(c(crate::theme::ICON())) } else { None },
        "buttons": buttons,
        "selected": if has("control-selected-bg") { Some(c(color("control-selected-bg", Color32::TRANSPARENT))) } else { None },
        "hover": if has("control-hover-bg") { Some(c(color("control-hover-bg", Color32::TRANSPARENT))) } else { None },
        "pageEdge": word("page-edge").unwrap_or_default(),
        "pageBorder": c(color("page-border", if light { Color32::from_gray(0xc8) } else { Color32::from_gray(0x50) })),
        "borderWidth": number("border-width", 1.0),
    })
}

/// The picker's choice for `app`: a theme file's path, or "" for none. True when it changed.
pub fn pick(app: &str, path: &str) -> bool {
    let r = if path.is_empty() { select(app, None) } else { select(app, Some(Path::new(path))) };
    match r {
        Ok(()) => true,
        Err(e) => {
            set_note(format!("Couldn't use it: {e}"));
            false
        }
    }
}

/// Copies a theme file into the themes folder and returns where it went (a theme of the same
/// file name is replaced).
pub fn import(src: &Path) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
    parse(&text, src)?;
    let dir = themes_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "theme".into());
    let to = dir.join(format!("{stem}.css"));
    if to != src {
        std::fs::write(&to, text).map_err(|e| e.to_string())?;
    }
    Ok(to)
}

/// Each frame: the active theme file is checked about once a second and read again when it
/// changed (editing it in a text editor shows at once). True when it was: the app re-applies its
/// appearance.
#[cfg(not(target_arch = "wasm32"))]
pub fn tick(ctx: &egui::Context) -> bool {
    guide(ctx);
    let now = ctx.input(|i| i.time);
    let Some((path, seen, last)) = SEEN.lock().ok().and_then(|s| s.clone()) else { return false };
    if now - last < 1.0 {
        ctx.request_repaint_after(std::time::Duration::from_millis(1100));
        return false;
    }
    if let Ok(mut s) = SEEN.lock() {
        *s = Some((path.clone(), seen, now));
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(1100));
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if modified.is_some_and(|m| m != seen) {
        if let Err(e) = load(&path) {
            if let Ok(mut p) = PROBLEMS.write() {
                *p = vec![e];
            }
            if let Ok(mut s) = SEEN.lock() {
                *s = modified.map(|m| (path, m, now));
            }
            return false;
        }
        return true;
    }
    false
}

// ---- the Appearance settings row and the guide ------------------------------------------------

/// Settings ▸ Appearance's Custom theme row: the picker (None, then the themes folder's),
/// Import Theme…, and See how (the guide). True when the theme changed (re-apply the appearance).
#[cfg(not(target_arch = "wasm32"))]
pub fn settings_ui(ui: &mut egui::Ui, app: &str) -> bool {
    let mut changed = false;
    let themes = list();
    let current = ACTIVE.read().ok().and_then(|a| a.as_ref().map(|p| p.path.clone()));
    let shown = if active() { name() } else { "None".to_string() };
    // two lines, so it fits a phone: the picker, then Import and See how
    crate::theme::combo("kn-usertheme").selected_text(shown).width(220.0_f32.min(ui.available_width())).show_ui(ui, |ui| {
        if ui.selectable_label(current.is_none(), "None").clicked() {
            let _ = select(app, None);
            changed = true;
        }
        for (n, p) in &themes {
            if ui.selectable_label(current.as_deref() == Some(p.as_path()), n).clicked() {
                match select(app, Some(p)) {
                    Ok(()) => changed = true,
                    Err(e) => set_note(format!("Couldn't use {n}: {e}")),
                }
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button("Import Theme…").clicked() {
            if let Some(f) = crate::files::dialog().add_filter("Theme", &["css", "bramble-theme", "txt"]).pick_file() {
                match import(&f).and_then(|to| select(app, Some(&to)).map(|_| to)) {
                    Ok(_) => {
                        set_note(String::new());
                        changed = true;
                    }
                    Err(e) => set_note(format!("Couldn't import it:\n{e}")),
                }
            }
        }
        if ui.link("See how").clicked() {
            GUIDE_OPEN.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    let note = NOTE.read().map(|n| n.clone()).unwrap_or_default();
    if !note.is_empty() {
        ui.label(egui::RichText::new(note).small().color(crate::theme::TEXT_DIM()));
    }
    let problems = PROBLEMS.read().map(|p| p.clone()).unwrap_or_default();
    if active() && !problems.is_empty() {
        ui.label(egui::RichText::new(format!("Some lines were skipped:\n{}", problems.iter().take(6).cloned().collect::<Vec<_>>().join("\n"))).small().color(Color32::from_rgb(0xe0, 0x8a, 0x2c)));
    }
    if active() {
        ui.label(egui::RichText::new("Edits to the theme file show as soon as it's saved.").small().color(crate::theme::TEXT_DIM()));
    }
    changed
}

fn set_note(s: String) {
    if let Ok(mut n) = NOTE.write() {
        *n = s;
    }
}

/// A theme to start from: every setting, commented.
pub fn sample() -> String {
    let mut s = String::from("/* My Theme: a Bramble Office theme.\n   Change what you like, delete the rest; anything left out keeps the built-in look.\n   Colours: #ff9500, rgb(255, 149, 0), orange, accent (the colour theme's), default (the built-in),\n   mix(accent, white, 30%), tint(accent, 8%) (a wash over the built-in), alpha(black, 20%). */\n\n:root {\n  --name: \"My Theme\";\n");
    for k in ["button-shape: rounded", "button-radius: 8", "icon-color: accent", "page-edge: shadow", "density: comfortable", "toolbar-labels: show"] {
        s += &format!("  --{k};\n");
    }
    s += "}\n\n@light {\n  --toolbar-bg: #ffffff;\n  --toolbar-button-bg: transparent;\n  --sidebar-bg: #f5f5f7;\n  --panel-bg: tint(accent, 3%);\n  --canvas-bg: #ececee;\n}\n\n@dark {\n  --toolbar-bg: #1c1c1e;\n  --panel-bg: tint(accent, 6%);\n}\n\n/* Every setting:\n";
    for st in SETTINGS {
        let kind = match st.kind {
            Kind::Color => "colour".to_string(),
            Kind::Number => "number".to_string(),
            Kind::Pair => "one or two numbers".to_string(),
            Kind::Word(w) => w.join(" | "),
        };
        s += &format!("   --{}: {}  ({})\n", st.key, kind, st.help);
    }
    s += "*/\n";
    s
}

/// The guide window (See how): how a theme file works, every setting, Save a sample.
#[cfg(not(target_arch = "wasm32"))]
pub fn guide(ctx: &egui::Context) {
    let mut open = GUIDE_OPEN.load(std::sync::atomic::Ordering::Relaxed);
    if !open {
        return;
    }
    crate::fitted_window(ctx, "Custom themes", &mut open, 560.0, |ui| {
        {
            ui.label("A theme is a small text file that changes how the app looks: colours, button shapes, spacing and icons. It works on top of Light / Dark and the colour theme, and only changes what it mentions.");
            ui.add_space(6.0);
            ui.label(crate::theme::bold("Make one"));
            ui.label("1. Click Save a sample theme… below and open the file in any text editor.\n2. Change the values you want and delete the lines you don't need.\n3. Back here, click Import Theme… and pick the file. It shows at once.\n4. Keep editing the imported copy: changes show each time you save it. (Open themes folder shows where it is.)");
            ui.horizontal(|ui| {
                if ui.button("Save a sample theme…").clicked() {
                    if let Some(f) = crate::files::dialog().set_file_name("My Theme.css").add_filter("Theme", &["css"]).save_file() {
                        let _ = std::fs::write(f, sample());
                    }
                }
                if ui.button("Open themes folder").clicked() {
                    let d = themes_dir();
                    let _ = std::fs::create_dir_all(&d);
                    let _ = crate::open_command(&d).spawn();
                }
            });
            ui.add_space(6.0);
            ui.label(crate::theme::bold("How it's written"));
            ui.code(":root  { --button-shape: rounded; --icon-color: accent; }\n@light { --toolbar-bg: #ffffff; }\n@dark  { --toolbar-bg: #1c1c1e; }");
            ui.label(":root is for both modes; @light and @dark only for theirs. Each line is --setting: value; and /* … */ is a comment.");
            ui.add_space(4.0);
            ui.label(crate::theme::bold("Colours"));
            ui.label("#ff9500 · rgb(255, 149, 0) · rgba(0, 0, 0, 20%) · names (white, black, orange, blue…) · transparent\naccent: the colour theme's main colour, so the theme suits every colour theme\ndefault: the built-in colour of that setting\nmix(accent, white, 30%) · tint(accent, 8%): a wash of a colour over the built-in · alpha(black, 20%)");
            ui.add_space(4.0);
            ui.label(crate::theme::bold("Every setting"));
            // (each setting on two lines: its name and values, then what it does, so it fits a phone)
            for st in SETTINGS {
                let kind = match st.kind {
                    Kind::Color => "colour".to_string(),
                    Kind::Number => "number".to_string(),
                    Kind::Pair => "1–2 numbers".to_string(),
                    Kind::Word(w) => w.join(" | "),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(format!("--{}", st.key));
                    ui.label(egui::RichText::new(kind).small().color(crate::theme::TEXT_DIM()));
                });
                ui.label(egui::RichText::new(st.help).small());
                ui.add_space(3.0);
            }
            ui.add_space(6.0);
            ui.label(crate::theme::bold("What a theme can't do"));
            ui.label("Move, add or remove buttons (use View ▸ Customize Toolbar), draw your own icons, or change your documents: it styles the app around them.");
        }
    });
    GUIDE_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_values_and_problems() {
        let t = "/* c */\n:root { --button-shape: rounded; --button-radius: 9px; --buton-padding: 4; }\n@light {\n  --toolbar-bg: #fff;\n  --accent: orange;\n}\n@dark { --toolbar-bg: rgb(28, 28, 30); --text: nonsense; }\n";
        let (p, problems) = parse(t, Path::new("/x/My-Theme.css")).unwrap();
        assert_eq!(p.name(), "My Theme");
        assert_eq!(p.get("toolbar-bg", true), Some("#fff"));
        assert_eq!(p.get("toolbar-bg", false), Some("rgb(28, 28, 30)"));
        assert_eq!(p.get("button-shape", false), Some("rounded"));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("did you mean “button-padding”"), "{problems:?}");
        assert!(problems[1].contains("line 7"), "{problems:?}");
    }

    #[test]
    fn colours() {
        let base = Color32::from_rgb(100, 100, 100);
        assert_eq!(parse_color("#ff9500", base).unwrap(), Color32::from_rgb(255, 149, 0));
        assert_eq!(parse_color("#fff", base).unwrap(), Color32::WHITE);
        assert_eq!(parse_color("rgb(1, 2, 3)", base).unwrap(), Color32::from_rgb(1, 2, 3));
        assert_eq!(parse_color("default", base).unwrap(), base);
        assert_eq!(parse_color("mix(black, white, 50%)", base).unwrap(), Color32::from_rgb(128, 128, 128));
        assert_eq!(parse_color("tint(white, 50%)", base).unwrap(), Color32::from_rgb(178, 178, 178));
        assert_eq!(parse_color("alpha(white, 50%)", base).unwrap().a(), 128);
        assert!(parse_color("mix(accent, white, 30%)", base).is_ok());
        assert!(parse_color("nope", base).is_err());
        assert!(parse_color("#12", base).is_err());
    }

    #[test]
    fn nothing_readable_is_an_error() {
        assert!(parse("--colour: red;", Path::new("t.css")).is_err());
        assert!(parse("", Path::new("t.css")).is_ok());
    }

    #[test]
    fn every_example_reads_without_problems_in_its_own_colour() {
        for ((file, text), accent) in EXAMPLES.iter().zip(["#ff9500", "#007aff", "#34c759", "#ffcc00"]) {
            let (t, problems) = parse(text, Path::new(file)).unwrap();
            assert!(problems.is_empty(), "{file}: {problems:?}");
            assert_eq!(format!("{}.css", t.name()), *file);
            assert_eq!(t.get("accent", true), Some(accent), "{file}");
        }
    }

    #[test]
    fn examples_go_in_once_and_a_deleted_one_stays_deleted() {
        let dir = std::env::temp_dir().join(format!("bramble-examples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        install_examples(&dir);
        assert!(EXAMPLES.iter().all(|(f, _)| dir.join(f).exists()));
        std::fs::remove_file(dir.join("iOS Blue.css")).unwrap();
        std::fs::write(dir.join("iOS Green.css"), "--name: \"Mine\";").unwrap();
        install_examples(&dir);
        assert!(!dir.join("iOS Blue.css").exists());
        assert_eq!(std::fs::read_to_string(dir.join("iOS Green.css")).unwrap(), "--name: \"Mine\";");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ios_orange_example_reads_without_problems() {
        let (t, problems) = parse(include_str!("../data/themes/ios-orange.css"), Path::new("iOS Orange.css")).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(t.name(), "iOS Orange");
        assert_eq!(t.get("toolbar-bg", true), Some("#ffffff"));
        assert_eq!(t.get("button-shape", false), Some("rounded"));
    }

    #[test]
    fn sample_reads_without_problems() {
        let (_, problems) = parse(&sample(), Path::new("My Theme.css")).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
    }
}
