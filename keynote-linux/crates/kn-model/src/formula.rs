//! Typed table formulas (Keynote 15.4, Mac round 30): parsed to Keynote's postfix AST node
//! array, evaluated, and written back as text for the cell editor.
//!
//! Storage, as Keynote writes it: cell references relative to the formula's cell (or absolute
//! with `$`), parentheses kept as a LIST node, `-5` as NUMBER 5 then NEGATION, IF's branches
//! wrapped in BEGIN_THUNK / END_THUNK, numbers with their Decimal128 form alongside.
//!
//! A reference into another table ("Table 2::B2", "Sheet 2::Table 1::B2:B5") is stored the
//! same way plus AST_cross_table_reference_extra_info.table_id: that table's formula owner uid
//! (Numbers N9). Its offsets are still relative to the formula's own cell.

use std::collections::HashMap;

use kn_format::Msg;

use crate::table::CellValue;

/// A number as plain text: "5", "0.67", "2.5".
fn plain(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A function Keynote knows, by its AST_function_node_index.
struct FnDef {
    name: &'static str,
    index: u64,
}

/// Function indices measured on the Mac (rounds 18, 30 and 31).
const FUNCTIONS: &[FnDef] = &[
    FnDef { name: "ABS", index: 1 },
    FnDef { name: "AND", index: 7 },
    FnDef { name: "AVERAGE", index: 15 },
    FnDef { name: "CEILING", index: 17 },
    FnDef { name: "CONCATENATE", index: 25 },
    FnDef { name: "COUNT", index: 30 },
    FnDef { name: "COUNTA", index: 31 },
    FnDef { name: "COUNTIF", index: 33 },
    FnDef { name: "DATE", index: 39 },
    FnDef { name: "DAY", index: 41 },
    FnDef { name: "FLOOR", index: 55 },
    FnDef { name: "IF", index: 62 },
    FnDef { name: "INDEX", index: 63 },
    FnDef { name: "INT", index: 65 },
    FnDef { name: "ISBLANK", index: 69 },
    FnDef { name: "LEFT", index: 76 },
    FnDef { name: "LEN", index: 77 },
    FnDef { name: "LOWER", index: 82 },
    FnDef { name: "MATCH", index: 83 },
    FnDef { name: "MAX", index: 84 },
    FnDef { name: "MEDIAN", index: 86 },
    FnDef { name: "MID", index: 87 },
    FnDef { name: "MIN", index: 88 },
    FnDef { name: "MOD", index: 92 },
    FnDef { name: "MONTH", index: 94 },
    FnDef { name: "NOT", index: 96 },
    FnDef { name: "NOW", index: 97 },
    FnDef { name: "OR", index: 102 },
    FnDef { name: "PI", index: 104 },
    FnDef { name: "POWER", index: 107 },
    FnDef { name: "PRODUCT", index: 113 },
    FnDef { name: "RAND", index: 118 },
    FnDef { name: "RIGHT", index: 124 },
    FnDef { name: "ROUND", index: 126 },
    FnDef { name: "ROUNDDOWN", index: 127 },
    FnDef { name: "ROUNDUP", index: 128 },
    FnDef { name: "SQRT", index: 139 },
    FnDef { name: "STDEV", index: 140 },
    FnDef { name: "SUMIF", index: 145 },
    FnDef { name: "SUMPRODUCT", index: 146 },
    FnDef { name: "TODAY", index: 154 },
    FnDef { name: "TRIM", index: 155 },
    FnDef { name: "UPPER", index: 158 },
    FnDef { name: "VLOOKUP", index: 165 },
    FnDef { name: "YEAR", index: 167 },
    FnDef { name: "SUM", index: 168 },
    FnDef { name: "AVERAGEIF", index: 234 },
    FnDef { name: "IFERROR", index: 235 },
    FnDef { name: "TEXTJOIN", index: 328 },
];

/// The functions Keydeck computes, then every other Keynote / Numbers function (parsed and
/// stored with its right index; Keynote computes those when it opens the file).
fn all_defs() -> &'static [FnDef] {
    static ALL: std::sync::OnceLock<Vec<FnDef>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v: Vec<FnDef> = FUNCTIONS.iter().map(|f| FnDef { name: f.name, index: f.index }).collect();
        for &(name, index) in crate::functions_all::ALL_FUNCTIONS {
            if !v.iter().any(|f| f.name == name) {
                v.push(FnDef { name, index });
            }
        }
        v
    })
}

fn fn_by_name(name: &str) -> Option<&'static FnDef> {
    let n = name.to_ascii_uppercase();
    let n = if n == "AVG" { "AVERAGE".to_string() } else { n };
    all_defs().iter().find(|f| f.name == n)
}

fn fn_by_index(i: u64) -> Option<&'static FnDef> {
    all_defs().iter().find(|f| f.index == i)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl Op {
    fn node(self) -> &'static str {
        match self {
            Op::Add => "ADDITION_NODE",
            Op::Sub => "SUBTRACTION_NODE",
            Op::Mul => "MULTIPLICATION_NODE",
            Op::Div => "DIVISION_NODE",
            Op::Pow => "POWER_NODE",
            Op::Concat => "CONCATENATION_NODE",
            Op::Eq => "EQUAL_TO_NODE",
            Op::Ne => "NOT_EQUAL_TO_NODE",
            Op::Lt => "LESS_THAN_NODE",
            Op::Gt => "GREATER_THAN_NODE",
            Op::Le => "LESS_THAN_OR_EQUAL_TO_NODE",
            Op::Ge => "GREATER_THAN_OR_EQUAL_TO_NODE",
        }
    }

    fn from_node(s: &str) -> Option<Op> {
        [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Pow, Op::Concat, Op::Eq, Op::Ne, Op::Lt, Op::Gt, Op::Le, Op::Ge].into_iter().find(|o| o.node() == s)
    }

    /// How Keynote shows it (×, ÷, −).
    fn text(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "−",
            Op::Mul => "×",
            Op::Div => "÷",
            Op::Pow => "^",
            Op::Concat => "&",
            Op::Eq => "=",
            Op::Ne => "≠",
            Op::Lt => "<",
            Op::Gt => ">",
            Op::Le => "≤",
            Op::Ge => "≥",
        }
    }

    fn prec(self) -> u8 {
        match self {
            Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge => 1,
            Op::Concat => 2,
            Op::Add | Op::Sub => 3,
            Op::Mul | Op::Div => 4,
            Op::Pow => 5,
        }
    }
}

/// A cell coordinate in a formula: relative to the formula's cell, or absolute (`$`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coord {
    pub v: i64,
    pub abs: bool,
}

impl Coord {
    fn at(self, base: u32) -> Option<u32> {
        let x = if self.abs { self.v } else { i64::from(base) + self.v };
        u32::try_from(x).ok()
    }
}

/// A table's formula owner uid (lower, upper): how a formula names another table.
pub type TableUid = (u64, u64);

/// Other tables' cells are read from the values map at row + band × BAND_ROWS (band 1, 2, …;
/// the formula's own table is band 0).
pub const BAND_ROWS: u32 = 1 << 22;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Num(f64),
    Str(String),
    Bool(bool),
    Ref { row: Coord, col: Coord },
    Range { r0: Coord, c0: Coord, r1: Coord, c1: Coord },
    /// A cell / range of another table.
    XRef { table: TableUid, row: Coord, col: Coord },
    XRange { table: TableUid, r0: Coord, c0: Coord, r1: Coord, c1: Coord },
    Bin(Op),
    Neg,
    Percent,
    List(u32),
    Func { index: u64, args: u32 },
    BeginThunk,
    EndThunk,
}

// ------------------------------------------------------------------------------- parsing

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    Cell(Coord, Coord),
    XCell(TableUid, Coord, Coord),
    Op(char),
    Open,
    Close,
    Comma,
    Colon,
}

/// "B2", "$B$2" -> (row, col) as written (absolute or not).
fn cell_tok(s: &str) -> Option<(u32, bool, u32, bool)> {
    let b = s.as_bytes();
    let mut i = 0;
    let col_abs = b.first() == Some(&b'$');
    if col_abs {
        i += 1;
    }
    let l0 = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == l0 || i - l0 > 3 {
        return None;
    }
    let letters = &s[l0..i];
    let row_abs = b.get(i) == Some(&b'$');
    if row_abs {
        i += 1;
    }
    let digits = &s[i..];
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let col = letters.to_ascii_uppercase().bytes().fold(0u32, |a, c| a * 26 + u32::from(c - b'A' + 1)) - 1;
    let row = digits.parse::<u32>().ok()?.checked_sub(1)?;
    Some((row, row_abs, col, col_abs))
}

/// Finds the table a formula names: (sheet, table) -> its uid, or why not.
pub type Resolve<'a> = dyn Fn(Option<&str>, &str) -> Result<TableUid, String> + 'a;

/// Characters that end a table or sheet name written without quotes.
fn ends_name(c: char) -> bool {
    matches!(c, '(' | ')' | ',' | ';' | ':' | '"' | '\'' | '+' | '-' | '−' | '*' | '×' | '/' | '÷' | '^' | '&' | '=' | '<' | '>' | '%' | '≠' | '≤' | '≥')
}

/// A table or sheet name with its "::" at s[i..] ("Table 2::", "'Q1-Sales'::"): (name, chars used).
pub fn name_part(s: &[char], i: usize) -> Option<(String, usize)> {
    let (name, j) = if s.get(i) == Some(&'\'') {
        let mut t = String::new();
        let mut j = i + 1;
        loop {
            match *s.get(j)? {
                '\'' if s.get(j + 1) == Some(&'\'') => {
                    t.push('\'');
                    j += 2;
                }
                '\'' => {
                    j += 1;
                    break;
                }
                ch => {
                    t.push(ch);
                    j += 1;
                }
            }
        }
        (t, j)
    } else {
        let mut j = i;
        while j < s.len() && !ends_name(s[j]) {
            j += 1;
        }
        (s[i..j].iter().collect::<String>().trim().to_string(), j)
    };
    (!name.is_empty() && s.get(j) == Some(&':') && s.get(j + 1) == Some(&':')).then_some((name, j + 2 - i))
}

/// A table or sheet name as a formula shows it: in single quotes when it holds a character
/// that would end it.
pub fn quote_name(n: &str) -> String {
    if n.is_empty() || n.trim() != n || n.chars().any(ends_name) {
        format!("'{}'", n.replace('\'', "''"))
    } else {
        n.to_string()
    }
}

fn tokens(text: &str, row: u32, col: u32, tables: &Resolve) -> Result<Vec<Tok>, String> {
    let s: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let coords = |r: u32, ra: bool, c: u32, ca: bool| {
        (Coord { v: if ra { i64::from(r) } else { i64::from(r) - i64::from(row) }, abs: ra }, Coord { v: if ca { i64::from(c) } else { i64::from(c) - i64::from(col) }, abs: ca })
    };
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // another table's cell: "Table 2::B2", "Sheet 2::Table 1::B2"
        if let Some((first, n1)) = name_part(&s, i) {
            let mut j = i + n1;
            let (sheet, table) = match name_part(&s, j) {
                Some((second, n2)) => {
                    j += n2;
                    (Some(first), second)
                }
                None => (None, first),
            };
            let st = j;
            while j < s.len() && (s[j].is_ascii_alphanumeric() || s[j] == '$') {
                j += 1;
            }
            let w: String = s[st..j].iter().collect();
            let (r, ra, c2, ca) = cell_tok(&w).ok_or(format!("“{}::” needs a cell after it, such as {}::B2", table, quote_name(&table)))?;
            let uid = tables(sheet.as_deref(), &table)?;
            let (rc, cc) = coords(r, ra, c2, ca);
            out.push(Tok::XCell(uid, rc, cc));
            i = j;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < s.len() && (s[i].is_ascii_digit() || s[i] == '.') {
                i += 1;
            }
            if i < s.len() && (s[i] == 'e' || s[i] == 'E') && s.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                i += 2;
                while i < s.len() && s[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = s[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("“{t}” isn't a number"))?));
            continue;
        }
        if c == '"' {
            let mut t = String::new();
            i += 1;
            loop {
                match s.get(i) {
                    None => return Err("a text in quotes isn't closed".into()),
                    Some('"') if s.get(i + 1) == Some(&'"') => {
                        t.push('"');
                        i += 2;
                    }
                    Some('"') => {
                        i += 1;
                        break;
                    }
                    Some(ch) => {
                        t.push(*ch);
                        i += 1;
                    }
                }
            }
            out.push(Tok::Str(t));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '$' || c == '_' {
            let st = i;
            while i < s.len() && (s[i].is_ascii_alphanumeric() || s[i] == '$' || s[i] == '_' || s[i] == '.') {
                i += 1;
            }
            let w: String = s[st..i].iter().collect();
            match cell_tok(&w) {
                Some((r, ra, c2, ca)) => {
                    let (rc, cc) = coords(r, ra, c2, ca);
                    out.push(Tok::Cell(rc, cc));
                }
                None => out.push(Tok::Name(w)),
            }
            continue;
        }
        let two: String = s[i..(i + 2).min(s.len())].iter().collect();
        let op = match two.as_str() {
            "<=" => Some('≤'),
            ">=" => Some('≥'),
            "<>" => Some('≠'),
            _ => None,
        };
        if let Some(o) = op {
            out.push(Tok::Op(o));
            i += 2;
            continue;
        }
        out.push(match c {
            '(' => Tok::Open,
            ')' => Tok::Close,
            ',' | ';' => Tok::Comma,
            ':' => Tok::Colon,
            '+' | '-' | '−' | '*' | '×' | '/' | '÷' | '^' | '&' | '=' | '<' | '>' | '%' | '≠' | '≤' | '≥' => Tok::Op(c),
            _ => return Err(format!("“{c}” can't be used in a formula")),
        });
        i += 1;
    }
    Ok(out)
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
    out: Vec<Node>,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    fn binop(&self) -> Option<Op> {
        match self.peek()? {
            Tok::Op('+') => Some(Op::Add),
            Tok::Op('-' | '−') => Some(Op::Sub),
            Tok::Op('*' | '×') => Some(Op::Mul),
            Tok::Op('/' | '÷') => Some(Op::Div),
            Tok::Op('^') => Some(Op::Pow),
            Tok::Op('&') => Some(Op::Concat),
            Tok::Op('=') => Some(Op::Eq),
            Tok::Op('≠') => Some(Op::Ne),
            Tok::Op('<') => Some(Op::Lt),
            Tok::Op('>') => Some(Op::Gt),
            Tok::Op('≤') => Some(Op::Le),
            Tok::Op('≥') => Some(Op::Ge),
            _ => None,
        }
    }

    /// Precedence climbing; operators of equal precedence group left to right.
    fn expr(&mut self, min: u8) -> Result<(), String> {
        self.unary()?;
        while let Some(op) = self.binop() {
            if op.prec() < min {
                break;
            }
            self.i += 1;
            self.expr(op.prec() + 1)?;
            self.out.push(Node::Bin(op));
        }
        Ok(())
    }

    fn unary(&mut self) -> Result<(), String> {
        match self.peek() {
            Some(Tok::Op('-' | '−')) => {
                self.i += 1;
                self.unary()?;
                self.out.push(Node::Neg);
            }
            Some(Tok::Op('+')) => {
                self.i += 1;
                self.unary()?;
            }
            _ => self.postfix()?,
        }
        Ok(())
    }

    fn postfix(&mut self) -> Result<(), String> {
        self.primary()?;
        while self.peek() == Some(&Tok::Op('%')) {
            self.i += 1;
            self.out.push(Node::Percent);
        }
        Ok(())
    }

    fn primary(&mut self) -> Result<(), String> {
        let t = self.peek().cloned().ok_or("the formula ends too early")?;
        self.i += 1;
        match t {
            Tok::Num(v) => self.out.push(Node::Num(v)),
            Tok::Str(s) => self.out.push(Node::Str(s)),
            Tok::Cell(r, c) => {
                if self.peek() == Some(&Tok::Colon) {
                    self.i += 1;
                    let Some(Tok::Cell(r1, c1)) = self.peek().cloned() else { return Err("a range needs a cell after “:”".into()) };
                    self.i += 1;
                    self.out.push(Node::Range { r0: r, c0: c, r1, c1 });
                } else {
                    self.out.push(Node::Ref { row: r, col: c });
                }
            }
            Tok::XCell(table, r, c) => {
                if self.peek() == Some(&Tok::Colon) {
                    self.i += 1;
                    let (r1, c1) = match self.peek().cloned() {
                        Some(Tok::Cell(r1, c1)) => (r1, c1),
                        Some(Tok::XCell(t1, r1, c1)) if t1 == table => (r1, c1),
                        Some(Tok::XCell(..)) => return Err("a range can't go from one table into another".into()),
                        _ => return Err("a range needs a cell after “:”".into()),
                    };
                    self.i += 1;
                    self.out.push(Node::XRange { table, r0: r, c0: c, r1, c1 });
                } else {
                    self.out.push(Node::XRef { table, row: r, col: c });
                }
            }
            Tok::Open => {
                self.expr(0)?;
                if self.peek() != Some(&Tok::Close) {
                    return Err("a “(” isn't closed".into());
                }
                self.i += 1;
                self.out.push(Node::List(1));
            }
            Tok::Name(n) if n.eq_ignore_ascii_case("TRUE") || n.eq_ignore_ascii_case("FALSE") => {
                if self.peek() == Some(&Tok::Open) && self.t.get(self.i + 1) == Some(&Tok::Close) {
                    self.i += 2;
                }
                self.out.push(Node::Bool(n.eq_ignore_ascii_case("TRUE")));
            }
            Tok::Name(n) => {
                let f = fn_by_name(&n).ok_or(format!("{} isn't a function Keydeck knows yet", n.to_ascii_uppercase()))?;
                if self.peek() != Some(&Tok::Open) {
                    return Err(format!("{} needs its arguments in parentheses", f.name));
                }
                self.i += 1;
                let mut args = 0;
                if self.peek() == Some(&Tok::Close) {
                    self.i += 1;
                } else {
                    loop {
                        // IF's branches are evaluated lazily: Keynote wraps them in thunks
                        let thunk = f.name == "IF" && args >= 1;
                        if thunk {
                            self.out.push(Node::BeginThunk);
                        }
                        self.expr(0)?;
                        if thunk {
                            self.out.push(Node::EndThunk);
                        }
                        args += 1;
                        match self.peek() {
                            Some(Tok::Comma) => self.i += 1,
                            Some(Tok::Close) => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("{}( isn't closed", f.name)),
                        }
                    }
                }
                self.out.push(Node::Func { index: f.index, args });
            }
            other => return Err(format!("unexpected {other:?}")),
        }
        Ok(())
    }
}

/// "=B2+B3" typed into (row, col) -> Keynote's node array.
pub fn parse(text: &str, row: u32, col: u32) -> Result<Vec<Node>, String> {
    parse_in(text, row, col, &|_, t| Err(format!("there's no table named “{t}”")))
}

/// [`parse`], with other tables' names found by `tables`.
pub fn parse_in(text: &str, row: u32, col: u32, tables: &Resolve) -> Result<Vec<Node>, String> {
    let body = text.trim().strip_prefix('=').ok_or("a formula starts with “=”")?;
    let mut p = Parser { t: tokens(body, row, col, tables)?, i: 0, out: Vec::new() };
    if p.t.is_empty() {
        return Err("the formula is empty".into());
    }
    p.expr(0)?;
    if p.i < p.t.len() {
        return Err("there is something extra at the end of the formula".into());
    }
    Ok(p.out)
}

// ---------------------------------------------------------------------- storage (AST)

/// Keynote's Decimal128 fields of a number node: (low, high).
fn decimal_parts(v: f64) -> (u64, u64) {
    // shortest decimal that round-trips, as coefficient × 10^exp
    let s = format!("{}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let digits = format!("{int}{frac}");
    let coeff: u128 = digits.trim_start_matches('0').parse().unwrap_or(0);
    let exp = -(frac.len() as i64);
    let biased = (6176 + exp) as u64;
    let low = coeff as u64;
    let high = (biased << 49) | ((coeff >> 64) as u64) | if v < 0.0 { 1 << 63 } else { 0 };
    (low, high)
}

pub fn write_nodes(nodes: &[Node], out: &mut Msg) {
    let arr = out.msg_mut_or_create("AST_node_array");
    for n in nodes {
        let m = arr.push_new("AST_node");
        // another table's cell or range: this table's form plus the other table's uid
        let (plain, table) = match n {
            Node::XRef { table, row, col } => (Node::Ref { row: *row, col: *col }, Some(*table)),
            Node::XRange { table, r0, c0, r1, c1 } => (Node::Range { r0: *r0, c0: *c0, r1: *r1, c1: *c1 }, Some(*table)),
            _ => (n.clone(), None),
        };
        match &plain {
            Node::Num(v) => {
                m.set_enum("AST_node_type", "NUMBER_NODE");
                m.set_f64("AST_number_node_number", *v);
                let (lo, hi) = decimal_parts(*v);
                m.set_u64("AST_number_node_decimal_low", lo);
                m.set_u64("AST_number_node_decimal_high", hi);
            }
            Node::Str(s) => {
                m.set_enum("AST_node_type", "STRING_NODE");
                m.set_str("AST_string_node_string", s);
            }
            Node::Bool(b) => {
                m.set_enum("AST_node_type", "BOOLEAN_NODE");
                m.set_bool("AST_boolean_node_boolean", *b);
            }
            Node::Ref { row, col } => {
                m.set_enum("AST_node_type", "CELL_REFERENCE_NODE");
                let c = m.msg_mut_or_create("AST_column");
                c.set_i64("column", col.v);
                c.set_bool("absolute", col.abs);
                let r = m.msg_mut_or_create("AST_row");
                r.set_i64("row", row.v);
                r.set_bool("absolute", row.abs);
            }
            Node::Range { r0, c0, r1, c1 } => {
                m.set_enum("AST_node_type", "COLON_TRACT_NODE");
                let sticky = m.msg_mut_or_create("AST_sticky_bits");
                sticky.set_bool("begin_row_is_absolute", r0.abs);
                sticky.set_bool("begin_column_is_absolute", c0.abs);
                sticky.set_bool("end_row_is_absolute", r1.abs);
                sticky.set_bool("end_column_is_absolute", c1.abs);
                let ct = m.msg_mut_or_create("AST_colon_tract");
                let span = |m: &mut Msg, a: Coord, b: Coord| {
                    let (lo, hi) = if a.v <= b.v { (a.v, b.v) } else { (b.v, a.v) };
                    m.set_i64("range_begin", lo);
                    if hi != lo {
                        m.set_i64("range_end", hi);
                    }
                };
                span(ct.push_new(if c0.abs { "absolute_column" } else { "relative_column" }), *c0, *c1);
                span(ct.push_new(if r0.abs { "absolute_row" } else { "relative_row" }), *r0, *r1);
                ct.set_bool("preserve_rectangular", true);
            }
            Node::Bin(op) => m.set_enum("AST_node_type", op.node()),
            Node::Neg => m.set_enum("AST_node_type", "NEGATION_NODE"),
            Node::Percent => m.set_enum("AST_node_type", "PERCENT_NODE"),
            Node::List(n) => {
                m.set_enum("AST_node_type", "LIST_NODE");
                m.set_u64("AST_list_node_numArgs", u64::from(*n));
            }
            Node::Func { index, args } => {
                m.set_enum("AST_node_type", "FUNCTION_NODE");
                m.set_u64("AST_function_node_index", *index);
                m.set_u64("AST_function_node_numArgs", u64::from(*args));
            }
            Node::BeginThunk => m.set_enum("AST_node_type", "BEGIN_THUNK_NODE"),
            Node::EndThunk => m.set_enum("AST_node_type", "END_THUNK_NODE"),
            Node::XRef { .. } | Node::XRange { .. } => unreachable!(),
        }
        if let Some((lo, hi)) = table {
            let id = m.msg_mut_or_create("AST_cross_table_reference_extra_info").msg_mut_or_create("table_id");
            id.set_u64("uuid_w0", lo & 0xffff_ffff);
            id.set_u64("uuid_w1", lo >> 32);
            id.set_u64("uuid_w2", hi & 0xffff_ffff);
            id.set_u64("uuid_w3", hi >> 32);
        }
    }
}

/// The other table a stored node refers to (its AST_cross_table_reference_extra_info).
pub fn cross_uid(n: &Msg) -> Option<TableUid> {
    let b = kn_format::tables::uuid_of_cf(n.msg("AST_cross_table_reference_extra_info")?.msg("table_id")?);
    Some((u64::from_le_bytes(b[..8].try_into().ok()?), u64::from_le_bytes(b[8..].try_into().ok()?)))
}

/// A stored formula's nodes (None when it uses a node this engine doesn't know).
pub fn read_nodes(f: &Msg) -> Option<Vec<Node>> {
    let mut out = Vec::new();
    for n in f.msg("AST_node_array")?.msgs("AST_node") {
        // a reference into another table or sheet ("Table 2::B2"): the table's uid
        let table = match n.has("AST_cross_table_reference_extra_info") {
            true => Some(cross_uid(n)?),
            false => None,
        };
        let t = n.enum_name("AST_node_type")?;
        let node = match t {
            "NUMBER_NODE" => Node::Num(n.f64("AST_number_node_number")?),
            "STRING_NODE" => Node::Str(n.str("AST_string_node_string").unwrap_or("").to_string()),
            "BOOLEAN_NODE" => Node::Bool(n.bool("AST_boolean_node_boolean").unwrap_or(false)),
            "CELL_REFERENCE_NODE" => {
                let c = n.msg("AST_column")?;
                let r = n.msg("AST_row")?;
                Node::Ref { row: Coord { v: r.i64("row")?, abs: r.bool("absolute").unwrap_or(false) }, col: Coord { v: c.i64("column")?, abs: c.bool("absolute").unwrap_or(false) } }
            }
            "COLON_TRACT_NODE" => {
                let ct = n.msg("AST_colon_tract")?;
                let span = |abs: &str, rel: &str| -> Option<(Coord, Coord)> {
                    let (m, a) = match ct.msg(abs) {
                        Some(m) => (m, true),
                        None => (ct.msg(rel)?, false),
                    };
                    let b = m.i64("range_begin")?;
                    let e = m.i64("range_end").unwrap_or(b);
                    Some((Coord { v: b, abs: a }, Coord { v: e, abs: a }))
                };
                let (r0, r1) = span("absolute_row", "relative_row")?;
                let (c0, c1) = span("absolute_column", "relative_column")?;
                Node::Range { r0, c0, r1, c1 }
            }
            "NEGATION_NODE" => Node::Neg,
            "PERCENT_NODE" => Node::Percent,
            "LIST_NODE" => Node::List(n.u32("AST_list_node_numArgs").unwrap_or(1)),
            "FUNCTION_NODE" => Node::Func { index: n.u64("AST_function_node_index")?, args: n.u32("AST_function_node_numArgs").unwrap_or(0) },
            "BEGIN_THUNK_NODE" => Node::BeginThunk,
            "END_THUNK_NODE" => Node::EndThunk,
            other => Node::Bin(Op::from_node(other)?),
        };
        out.push(match (node, table) {
            (n, None) => n,
            (Node::Ref { row, col }, Some(table)) => Node::XRef { table, row, col },
            (Node::Range { r0, c0, r1, c1 }, Some(table)) => Node::XRange { table, r0, c0, r1, c1 },
            _ => return None,
        });
    }
    Some(out)
}

// ------------------------------------------------------------------------- evaluation

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Text(String),
    Bool(bool),
    /// A cell or range (for functions that read ranges), as absolute cells.
    Cells(Vec<(u32, u32)>),
    Err(String),
    /// A date and time: seconds since 2001-01-01 00:00 (as a date cell holds it).
    Date(f64),
    /// A duration in seconds (a date minus a date, a duration cell).
    Dur(f64),
}

fn cell_value(values: &HashMap<(u32, u32), CellValue>, rc: (u32, u32)) -> Value {
    match values.get(&rc) {
        Some(CellValue::Number(x)) => Value::Num(*x),
        Some(CellValue::Date(x)) => Value::Date(*x),
        Some(CellValue::Duration(x)) => Value::Dur(*x),
        Some(CellValue::Text(t)) => Value::Text(t.clone()),
        Some(CellValue::Bool(b)) => Value::Bool(*b),
        _ => Value::Num(0.0),
    }
}

/// A one-cell reference as the value it holds; anything else as it is.
fn scalar(v: Value, values: &HashMap<(u32, u32), CellValue>) -> Value {
    match v {
        Value::Cells(c) if c.len() == 1 => cell_value(values, c[0]),
        v => v,
    }
}

// ------------------------------------------------------------------------- dates

const DAY: f64 = 86400.0;
/// 2001-01-01 (where a date cell's seconds count from) in days since 1970.
const DAYS_TO_2001: i64 = 11323;

fn date_from_days(days_1970: i64) -> f64 {
    (days_1970 - DAYS_TO_2001) as f64 * DAY
}

/// A date's day (days since 1970) and the seconds into it.
fn split_date(secs: f64) -> (i64, f64) {
    let d = (secs / DAY).floor();
    (d as i64 + DAYS_TO_2001, secs - d * DAY)
}

fn ymd(secs: f64) -> (i64, i64, i64) {
    civil_from_days(split_date(secs).0)
}

/// Days since 1970 of year y, month m (past 12 or under 1: into the next or last years) and day d
/// (past the month's end: into the next months), as DATE takes them.
fn days_from_parts(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) + 1);
    days_from_civil(y, m, 1) + d - 1
}

fn days_in_month(y: i64, m: i64) -> i64 {
    days_from_parts(y, m + 1, 1) - days_from_parts(y, m, 1)
}

/// The same day `months` later (or earlier), the month's last day when it has no such day.
fn add_months(secs: f64, months: i64) -> f64 {
    let (day, time) = split_date(secs);
    let (y, m, d) = civil_from_days(day);
    let (y2, m2) = (y + (m - 1 + months).div_euclid(12), (m - 1 + months).rem_euclid(12) + 1);
    date_from_days(days_from_civil(y2, m2, d.min(days_in_month(y2, m2)))) + time
}

/// The computer's offset from UTC in seconds, asked once: TODAY and NOW give the local date.
fn local_offset() -> i64 {
    static OFF: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| {
        #[cfg(target_arch = "wasm32")]
        return 0;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", "[int][TimeZoneInfo]::Local.GetUtcOffset([DateTime]::Now).TotalMinutes"])
                .creation_flags(0x0800_0000)
                .output();
            return out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i64>().ok()).map_or(0, |m| m * 60);
        }
        #[cfg(not(any(windows, target_arch = "wasm32")))]
        {
            // "+0100", "-0500"
            let out = std::process::Command::new("date").arg("+%z").output();
            let z = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
            let (sign, rest) = match z.as_bytes().first() {
                Some(b'-') => (-1, &z[1..]),
                Some(b'+') => (1, &z[1..]),
                _ => return 0,
            };
            let (h, m) = (rest.get(0..2).and_then(|x| x.parse::<i64>().ok()), rest.get(2..4).and_then(|x| x.parse::<i64>().ok()));
            match (h, m) {
                (Some(h), Some(m)) => sign * (h * 3600 + m * 60),
                _ => 0,
            }
        }
    })
}

/// Now, local time, as a date's seconds.
fn now_secs() -> f64 {
    let unix = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    unix + local_offset() as f64 - DAYS_TO_2001 as f64 * DAY
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// A date written out ("3/9/27", "3/9/2027", "2027-03-09", "March 9, 2027", "9 March 2027",
/// "Mar 9 2027", any of them followed by a time such as "7:30 PM" or "19:30"), US order as
/// Numbers reads it: seconds since 2001.
pub fn parse_date(s: &str) -> Option<f64> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    // the time, if any: the part from the first word with a ':' (and an AM/PM after it)
    let words: Vec<&str> = s.split_whitespace().collect();
    let tpos = words.iter().position(|w| w.contains(':') && w.chars().next().is_some_and(|c| c.is_ascii_digit()));
    let (date_words, time) = match tpos {
        Some(i) => {
            let tw = &words[i..];
            let (hms, ampm) = (tw[0], tw.get(1).copied().or_else(|| ["am", "pm"].iter().find(|x| tw[0].ends_with(*x)).copied()));
            let hms = hms.trim_end_matches("am").trim_end_matches("pm");
            let p: Vec<i64> = hms.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
            let (mut h, mi, se) = (*p.first()?, *p.get(1).unwrap_or(&0), *p.get(2).unwrap_or(&0));
            match ampm {
                Some("pm") if h < 12 => h += 12,
                Some("am") if h == 12 => h = 0,
                _ => {}
            }
            if !(0..24).contains(&h) || !(0..60).contains(&mi) || !(0..60).contains(&se) {
                return None;
            }
            (&words[..i], (h * 3600 + mi * 60 + se) as f64)
        }
        None => (&words[..], 0.0),
    };
    let d = date_words.join(" ").replace(',', " ");
    let year = |y: i64| if y < 100 { 2000 + y } else { y };
    let ok = |y: i64, m: i64, dd: i64| (1..=12).contains(&m) && dd >= 1 && dd <= days_in_month(y, m);
    let nums: Vec<&str> = d.split(['/', '-', '.']).map(str::trim).collect();
    let (y, m, dd) = if nums.len() == 3 && nums.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())) {
        let n: Vec<i64> = nums.iter().map(|x| x.parse().unwrap_or(0)).collect();
        if nums[0].len() == 4 { (n[0], n[1], n[2]) } else { (year(n[2]), n[0], n[1]) }
    } else {
        // month names: "march 9 2027", "9 march 2027", "mar 9"
        let w: Vec<&str> = d.split_whitespace().collect();
        let mi = w.iter().position(|x| x.len() >= 3 && MONTHS.iter().any(|mn| x.starts_with(mn)))?;
        let m = MONTHS.iter().position(|mn| w[mi].starts_with(mn))? as i64 + 1;
        let others: Vec<i64> = w.iter().enumerate().filter(|(i, _)| *i != mi).map(|(_, x)| x.trim_end_matches(['s', 't', 'n', 'd', 'r', 'h']).parse().ok()).collect::<Option<_>>()?;
        match others.as_slice() {
            [dd, y] => (year(*y), m, *dd),
            _ => return None,
        }
    };
    ok(y, m, dd).then(|| date_from_days(days_from_civil(y, m, dd)) + time)
}

/// A date a formula is given: a date, or text that reads as one.
fn date_of(v: &Value, values: &HashMap<(u32, u32), CellValue>) -> Result<f64, String> {
    match v {
        Value::Date(s) => Ok(*s),
        Value::Cells(c) if c.len() == 1 => date_of(&cell_value(values, c[0]), values),
        Value::Text(t) => parse_date(t).ok_or_else(|| format!("“{t}” isn't a date")),
        Value::Err(e) => Err(e.clone()),
        Value::Cells(_) => Err("a range can't be used here".into()),
        _ => Err("a date is needed here".into()),
    }
}

/// A date as text: "3/9/27", with its time when it has one ("3/9/27 7:30 PM").
pub(crate) fn date_value_text(secs: f64) -> String {
    let (day, time) = split_date(secs);
    if time < 0.5 {
        return date_text(day);
    }
    let (h, mi) = ((time / 3600.0) as i64, ((time % 3600.0) / 60.0) as i64);
    format!("{} {}:{mi:02} {}", date_text(day), if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

/// A duration as Numbers shows one by default: "5d", "1d 3h 20m", "45s".
fn dur_text(secs: f64) -> String {
    let neg = secs < 0.0;
    let mut s = secs.abs().round() as i64;
    let mut parts = Vec::new();
    for (unit, n) in [("w", 604800), ("d", 86400), ("h", 3600), ("m", 60), ("s", 1)] {
        if s >= n {
            parts.push(format!("{}{unit}", s / n));
            s %= n;
        }
    }
    let t = if parts.is_empty() { "0s".to_string() } else { parts.join(" ") };
    if neg { format!("-{t}") } else { t }
}

fn num(v: &Value, values: &HashMap<(u32, u32), CellValue>) -> Result<f64, String> {
    match v {
        Value::Num(x) => Ok(*x),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::Text(t) => t.trim().parse().map_err(|_| format!("“{t}” isn't a number")),
        Value::Cells(c) if c.len() == 1 => num(&cell_value(values, c[0]), values),
        Value::Cells(_) => Err("a range can't be used here".into()),
        Value::Err(e) => Err(e.clone()),
        Value::Date(_) => Err("a date can't be used as a number here (YEAR, DAYS or DATEDIF give numbers from dates)".into()),
        // (a duration counts in seconds, as a duration cell always has)
        Value::Dur(x) => Ok(*x),
    }
}

fn text(v: &Value, values: &HashMap<(u32, u32), CellValue>) -> String {
    match v {
        Value::Num(x) => plain(*x),
        Value::Text(t) => t.clone(),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Cells(c) if c.len() == 1 => text(&cell_value(values, c[0]), values),
        Value::Date(s) => date_value_text(*s),
        Value::Dur(s) => dur_text(*s),
        _ => String::new(),
    }
}

/// The numbers a function argument stands for (ranges: the numbers in them).
fn numbers(v: &Value, values: &HashMap<(u32, u32), CellValue>, out: &mut Vec<f64>) {
    match v {
        Value::Cells(cells) => {
            for rc in cells {
                if let Some(CellValue::Number(x) | CellValue::Duration(x)) = values.get(rc) {
                    out.push(*x);
                }
            }
        }
        Value::Num(x) | Value::Dur(x) => out.push(*x),
        Value::Bool(b) => out.push(if *b { 1.0 } else { 0.0 }),
        _ => {}
    }
}

/// The dates a function argument stands for (ranges: the dates in them).
fn dates(v: &Value, values: &HashMap<(u32, u32), CellValue>, out: &mut Vec<f64>) {
    match v {
        Value::Cells(cells) => out.extend(cells.iter().filter_map(|rc| match values.get(rc) {
            Some(CellValue::Date(x)) => Some(*x),
            _ => None,
        })),
        Value::Date(x) => out.push(*x),
        _ => {}
    }
}

/// A criteria string of SUMIF / COUNTIF / AVERAGEIF (">2", "<=3", "<>a", "abc", 5) applied to a value.
fn meets(criteria: &Value, v: &CellValue, values: &HashMap<(u32, u32), CellValue>) -> bool {
    let c = text(criteria, values);
    let (op, rest) = ["<=", ">=", "<>", "=", "<", ">"].iter().find_map(|o| c.strip_prefix(o).map(|r| (*o, r))).unwrap_or(("=", c.as_str()));
    // (a date against a date written in the criteria: ">"&DATE(2026;1;1), "<=3/1/27")
    if let (CellValue::Date(x), Some(n)) = (v, parse_date(rest)) {
        return match op {
            "<=" => *x <= n,
            ">=" => *x >= n,
            "<>" => *x != n,
            "<" => *x < n,
            ">" => *x > n,
            _ => *x == n,
        };
    }
    let vn = match v {
        CellValue::Number(x) | CellValue::Duration(x) => Some(*x),
        _ => None,
    };
    match (rest.trim().parse::<f64>(), vn) {
        (Ok(n), Some(x)) => match op {
            "<=" => x <= n,
            ">=" => x >= n,
            "<>" => x != n,
            "<" => x < n,
            ">" => x > n,
            _ => x == n,
        },
        _ => {
            let vt = match v {
                CellValue::Text(t) => t.to_lowercase(),
                CellValue::Number(x) => plain(*x),
                _ => String::new(),
            };
            let eq = vt == rest.to_lowercase();
            if op == "<>" { !eq } else { op == "=" && eq }
        }
    }
}

/// Days since 1970 of a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A date as Keynote shows it by default ("1/2/26").
fn date_text(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{m}/{d}/{:02}", y.rem_euclid(100))
}

fn call(f: &FnDef, args: Vec<Value>, values: &HashMap<(u32, u32), CellValue>) -> Value {
    let all = |args: &[Value]| {
        let mut v = Vec::new();
        for a in args {
            numbers(a, values, &mut v);
        }
        v
    };
    // a single value (a one-cell reference stands for its value)
    let one = |i: usize| -> Value {
        match args.get(i) {
            Some(Value::Cells(c)) if c.len() == 1 => cell_value(values, c[0]),
            Some(v) => v.clone(),
            None => Value::Err(format!("{} needs more arguments", f.name)),
        }
    };
    let n = |i: usize| num(&one(i), values);
    let s = |i: usize| text(&one(i), values);
    let truth = |v: &Value| -> Result<bool, String> {
        match v {
            Value::Bool(b) => Ok(*b),
            Value::Cells(c) => Ok(c.iter().all(|rc| num(&cell_value(values, *rc), values).map(|x| x != 0.0).unwrap_or(false))),
            v => num(v, values).map(|x| x != 0.0),
        }
    };
    let cells_of = |i: usize| -> Vec<(u32, u32)> {
        match args.get(i) {
            Some(Value::Cells(c)) => c.clone(),
            _ => Vec::new(),
        }
    };
    let r = (|| -> Result<Value, String> {
        Ok(match f.name {
            "SUM" => Value::Num(all(&args).iter().sum()),
            "AVERAGE" => {
                let v = all(&args);
                if v.is_empty() {
                    return Err("AVERAGE needs at least one number".into());
                }
                Value::Num(v.iter().sum::<f64>() / v.len() as f64)
            }
            "MIN" | "MAX" => {
                let min = f.name == "MIN";
                let pick = |v: Vec<f64>| v.into_iter().fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| if min { m.min(x) } else { m.max(x) })));
                let nums = all(&args);
                let mut ds = Vec::new();
                for a in &args {
                    dates(a, values, &mut ds);
                }
                // (of dates: the earliest or latest date)
                if nums.is_empty() && !ds.is_empty() {
                    Value::Date(pick(ds).unwrap_or(0.0))
                } else {
                    Value::Num(pick(nums).unwrap_or(0.0))
                }
            }
            "COUNT" => Value::Num(all(&args).len() as f64),
            "COUNTA" => Value::Num(
                args.iter()
                    .map(|a| match a {
                        Value::Cells(c) => c.iter().filter(|rc| values.get(rc).is_some_and(|v| !matches!(v, CellValue::Empty))).count(),
                        _ => 1,
                    })
                    .sum::<usize>() as f64,
            ),
            "PRODUCT" => {
                let v = all(&args);
                Value::Num(if v.is_empty() { 0.0 } else { v.iter().product() })
            }
            "MEDIAN" => {
                let mut v = all(&args);
                if v.is_empty() {
                    return Err("MEDIAN needs at least one number".into());
                }
                v.sort_by(|a, b| a.total_cmp(b));
                let m = v.len() / 2;
                Value::Num(if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2.0 })
            }
            "STDEV" => {
                let v = all(&args);
                if v.len() < 2 {
                    return Err("STDEV needs at least two numbers".into());
                }
                let mean = v.iter().sum::<f64>() / v.len() as f64;
                Value::Num((v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt())
            }
            "SUMPRODUCT" => {
                let lists: Vec<Vec<(u32, u32)>> = (0..args.len()).map(cells_of).collect();
                let len = lists.first().map(|l| l.len()).unwrap_or(0);
                if lists.iter().any(|l| l.len() != len) {
                    return Err("SUMPRODUCT needs ranges of the same size".into());
                }
                Value::Num((0..len).map(|k| lists.iter().map(|l| num(&cell_value(values, l[k]), values).unwrap_or(0.0)).product::<f64>()).sum())
            }
            "ABS" => Value::Num(n(0)?.abs()),
            "INT" => Value::Num(n(0)?.floor()),
            "SQRT" => {
                let x = n(0)?;
                if x < 0.0 {
                    return Err("SQRT of a negative number".into());
                }
                Value::Num(x.sqrt())
            }
            "POWER" => Value::Num(n(0)?.powf(n(1)?)),
            "MOD" => {
                let (a, b) = (n(0)?, n(1)?);
                if b == 0.0 {
                    return Err("division by zero".into());
                }
                Value::Num(a - b * (a / b).floor())
            }
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
                let x = n(0)?;
                let d = if args.len() > 1 { n(1)?.round() as i32 } else { 0 };
                let k = 10f64.powi(d);
                let y = x * k;
                let r = match f.name {
                    "ROUNDUP" => y.abs().ceil() * y.signum(),
                    "ROUNDDOWN" => y.abs().floor() * y.signum(),
                    _ => y.round(),
                };
                Value::Num(r / k)
            }
            "CEILING" | "FLOOR" => {
                let x = n(0)?;
                let m = if args.len() > 1 { n(1)? } else { 1.0 };
                if m == 0.0 {
                    return Ok(Value::Num(0.0));
                }
                Value::Num(if f.name == "CEILING" { (x / m).ceil() * m } else { (x / m).floor() * m })
            }
            "PI" => Value::Num(std::f64::consts::PI),
            "RAND" => {
                let t = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(1);
                Value::Num(f64::from(t.wrapping_mul(2654435761) % 1_000_000) / 1_000_000.0)
            }
            "AND" => Value::Bool(args.iter().map(&truth).collect::<Result<Vec<_>, _>>()?.into_iter().all(|b| b)),
            "OR" => Value::Bool(args.iter().map(&truth).collect::<Result<Vec<_>, _>>()?.into_iter().any(|b| b)),
            "NOT" => Value::Bool(!truth(&one(0))?),
            "ISBLANK" => Value::Bool(cells_of(0).iter().all(|rc| values.get(rc).is_none_or(|v| matches!(v, CellValue::Empty)))),
            "IFERROR" => match one(0) {
                Value::Err(_) => one(1),
                v => v,
            },
            "CONCATENATE" => Value::Text((0..args.len()).map(s).collect()),
            "TEXTJOIN" => {
                let delim = s(0);
                let skip = truth(&one(1))?;
                let mut parts = Vec::new();
                for a in args.iter().skip(2) {
                    match a {
                        Value::Cells(c) => {
                            for rc in c {
                                let t = text(&cell_value(values, *rc), values);
                                let empty = values.get(rc).is_none_or(|v| matches!(v, CellValue::Empty));
                                if !(skip && empty) {
                                    parts.push(t);
                                }
                            }
                        }
                        v => parts.push(text(v, values)),
                    }
                }
                Value::Text(parts.join(&delim))
            }
            "LEN" => Value::Num(s(0).chars().count() as f64),
            "LEFT" | "RIGHT" => {
                let t: Vec<char> = s(0).chars().collect();
                let k = if args.len() > 1 { n(1)?.max(0.0) as usize } else { 1 }.min(t.len());
                Value::Text(if f.name == "LEFT" { t[..k].iter().collect() } else { t[t.len() - k..].iter().collect() })
            }
            "MID" => {
                let t: Vec<char> = s(0).chars().collect();
                let start = (n(1)?.max(1.0) as usize - 1).min(t.len());
                let k = (n(2)?.max(0.0) as usize).min(t.len() - start);
                Value::Text(t[start..start + k].iter().collect())
            }
            "UPPER" => Value::Text(s(0).to_uppercase()),
            "LOWER" => Value::Text(s(0).to_lowercase()),
            "TRIM" => Value::Text(s(0).split_whitespace().collect::<Vec<_>>().join(" ")),
            "SUMIF" | "COUNTIF" | "AVERAGEIF" => {
                let crit = one(1);
                let test = cells_of(0);
                let sum_cells = if args.len() > 2 { cells_of(2) } else { test.clone() };
                let mut hits = Vec::new();
                for (k, rc) in test.iter().enumerate() {
                    if meets(&crit, values.get(rc).unwrap_or(&CellValue::Empty), values) {
                        hits.push(sum_cells.get(k).copied().unwrap_or(*rc));
                    }
                }
                let nums: Vec<f64> = hits.iter().filter_map(|rc| num(&cell_value(values, *rc), values).ok()).collect();
                match f.name {
                    "COUNTIF" => Value::Num(hits.len() as f64),
                    "SUMIF" => Value::Num(nums.iter().sum()),
                    _ => {
                        if nums.is_empty() {
                            return Err("AVERAGEIF found nothing to average".into());
                        }
                        Value::Num(nums.iter().sum::<f64>() / nums.len() as f64)
                    }
                }
            }
            "INDEX" => {
                let c = cells_of(0);
                let (r0, c0) = c.first().copied().ok_or("INDEX needs a range")?;
                let (r1, c1) = c.last().copied().unwrap_or((r0, c0));
                let width = c1 - c0 + 1;
                let (row, col) = (n(1)? as i64, if args.len() > 2 { n(2)? as i64 } else { 1 });
                // a single column (or row) range takes the one index along it
                let (row, col) = if width == 1 || r1 != r0 { (row, col) } else { (1, row) };
                if row < 1 || col < 1 || row as u32 > r1 - r0 + 1 || col as u32 > width {
                    return Err("INDEX is outside the range".into());
                }
                cell_value(values, (r0 + row as u32 - 1, c0 + col as u32 - 1))
            }
            "MATCH" => {
                let want = one(0);
                let c = cells_of(1);
                let exact = args.len() < 3 || n(2)? == 0.0;
                let wn = num(&want, values).ok();
                let pos = c.iter().position(|rc| {
                    let v = cell_value(values, *rc);
                    match (wn, num(&v, values).ok()) {
                        (Some(a), Some(b)) if exact => a == b,
                        (Some(a), Some(b)) => b <= a,
                        _ => text(&v, values).eq_ignore_ascii_case(&text(&want, values)),
                    }
                });
                Value::Num((pos.ok_or("MATCH found no match")? + 1) as f64)
            }
            "VLOOKUP" => {
                let want = one(0);
                let c = cells_of(1);
                let (r0, c0) = c.first().copied().ok_or("VLOOKUP needs a range")?;
                let (r1, _) = c.last().copied().unwrap_or((r0, c0));
                let col = n(2)? as u32;
                let exact = args.len() > 3 && !truth(&one(3))?;
                let wn = num(&want, values).ok();
                let mut found = None;
                for r in r0..=r1 {
                    let v = cell_value(values, (r, c0));
                    let hit = match (wn, num(&v, values).ok()) {
                        (Some(a), Some(b)) if exact => a == b,
                        (Some(a), Some(b)) => b <= a,
                        _ => text(&v, values).eq_ignore_ascii_case(&text(&want, values)),
                    };
                    if hit {
                        found = Some(r);
                        if exact {
                            break;
                        }
                    }
                }
                let r = found.ok_or("VLOOKUP found no match")?;
                cell_value(values, (r, c0 + col.max(1) - 1))
            }
            "DATE" => Value::Date(date_from_days(days_from_parts(n(0)? as i64, n(1)? as i64, n(2)? as i64))),
            "TODAY" => Value::Date(split_date(now_secs()).0.pipe(date_from_days)),
            "NOW" => Value::Date(now_secs()),
            "DATEVALUE" => Value::Date(split_date(date_of(&one(0), values)?).0.pipe(date_from_days)),
            "YEAR" | "MONTH" | "DAY" => {
                let (y, m, d) = ymd(date_of(&one(0), values)?);
                Value::Num(match f.name {
                    "YEAR" => y,
                    "MONTH" => m,
                    _ => d,
                } as f64)
            }
            "HOUR" | "MINUTE" | "SECOND" => {
                let t = split_date(date_of(&one(0), values)?).1.round() as i64;
                Value::Num(match f.name {
                    "HOUR" => t / 3600,
                    "MINUTE" => t % 3600 / 60,
                    _ => t % 60,
                } as f64)
            }
            // day of the week: 1 Sunday … 7 Saturday; type 2: 1 Monday … 7 Sunday; type 3: 0 Monday … 6 Sunday
            "WEEKDAY" => {
                let mon0 = (split_date(date_of(&one(0), values)?).0 + 3).rem_euclid(7);
                let kind = if args.len() > 1 { n(1)? as i64 } else { 1 };
                Value::Num(match kind {
                    2 => mon0 + 1,
                    3 => mon0,
                    _ => (mon0 + 1) % 7 + 1,
                } as f64)
            }
            // the week of the year, weeks starting Sunday (type 1) or Monday (type 2)
            "WEEKNUM" => {
                let day = split_date(date_of(&one(0), values)?).0;
                let (y, _, _) = civil_from_days(day);
                let jan1 = days_from_civil(y, 1, 1);
                let start_monday = args.len() > 1 && n(1)? as i64 == 2;
                let wd = |d: i64| if start_monday { (d + 3).rem_euclid(7) } else { (d + 4).rem_euclid(7) };
                Value::Num(((day - jan1 + wd(jan1)) / 7 + 1) as f64)
            }
            "DAYS" => Value::Num((split_date(date_of(&one(0), values)?).0 - split_date(date_of(&one(1), values)?).0) as f64),
            "DATEDIF" => {
                let (a, b) = (date_of(&one(0), values)?, date_of(&one(1), values)?);
                if b < a {
                    return Err("the start date is after the end date".into());
                }
                let ((y0, m0, d0), (y1, m1, d1)) = (ymd(a), ymd(b));
                let mut months = (y1 - y0) * 12 + (m1 - m0);
                if d1 < d0 {
                    months -= 1;
                }
                let unit = text(&one(2), values).to_uppercase();
                Value::Num(match unit.as_str() {
                    "D" => (split_date(b).0 - split_date(a).0) as f64,
                    "M" => months as f64,
                    "Y" => (months / 12) as f64,
                    "YM" => (months % 12) as f64,
                    // days past the last whole month
                    "MD" => (split_date(b).0 - split_date(add_months(a, months)).0) as f64,
                    // days past the last whole year
                    "YD" => (split_date(b).0 - split_date(add_months(a, months / 12 * 12)).0) as f64,
                    _ => return Err(format!("“{unit}” isn't a DATEDIF unit (D, M, Y, MD, YM or YD)")),
                })
            }
            "EDATE" => Value::Date(add_months(date_of(&one(0), values)?, n(1)? as i64)),
            "EOMONTH" => {
                let (y, m, _) = ymd(add_months(date_of(&one(0), values)?, n(1)? as i64));
                Value::Date(date_from_days(days_from_civil(y, m, days_in_month(y, m))))
            }
            // working days from one date to another, both counted (Monday to Friday)
            "NETWORKDAYS" => {
                let (a, b) = (split_date(date_of(&one(0), values)?).0, split_date(date_of(&one(1), values)?).0);
                let (lo, hi, sign) = if a <= b { (a, b, 1) } else { (b, a, -1) };
                Value::Num((sign * (lo..=hi).filter(|d| (d + 3).rem_euclid(7) < 5).count() as i64) as f64)
            }
            "DUR2DAYS" => match one(0) {
                Value::Dur(s) => Value::Num(s / DAY),
                v => Value::Num(num(&v, values)? / DAY),
            },
            // DURATION(weeks, days, hours, minutes, seconds, milliseconds)
            "DURATION" => {
                let mut s = 0.0;
                for (i, unit) in [604800.0, DAY, 3600.0, 60.0, 1.0, 0.001].into_iter().enumerate() {
                    if i < args.len() {
                        s += n(i)? * unit;
                    }
                }
                Value::Dur(s)
            }
            _ => return Err(format!("{} can't be calculated yet", f.name)),
        })
    })();
    r.unwrap_or_else(Value::Err)
}

/// Quotes a document's remote data store holds (STOCK / STOCKH): (function index 298 / 299,
/// symbol in capitals, attribute, date as seconds since 2001 for STOCKH) -> value.
pub type RemoteValues = HashMap<(u32, String, u32, Option<i64>), Value>;

/// STOCK / STOCKH attribute names and Numbers' numbers for them (Mac N23: matched against
/// Numbers' own STOCK() results and its stored quotes).
pub const STOCK_ATTRIBUTES: &[(&str, u32)] = &[
    ("price", 24),
    ("change", 7),
    ("percent change", 22),
    ("open", 20),
    ("high", 9),
    ("low", 10),
    ("volume", 25),
    ("market cap", 17),
    ("52-week high", 15),
    ("52-week low", 16),
    ("eps", 13),
    ("yield", 12),
    ("beta", 4),
    ("name", 18),
    ("exchange", 14),
    ("currency", 8),
    ("symbol", 26),
    ("close", 23),
    // the popover's other labels, accepted by name too (N24)
    ("1-year target", 19),
    ("avg. 3-month volume", 3),
    ("annual dividend", 11),
    ("p/e ratio", 21),
    ("previous close", 23),
];

/// STOCK's attribute codes (=STOCK("AAPL",0) is the price), the label Numbers' stock popover
/// gives each (its 22 items, in this order) and the stored attribute the document keeps the
/// value under. Codes 13, 14, 17 and 18 aren't used (Numbers gives an error). Every code and
/// stored id is confirmed by Mac rounds N23 / N24 (a STOCK() per code, matched by value with the
/// file's stored quotes; price 24 vs previous close 23 by N23's STOCK(…,"price")).
pub const STOCK_ARGS: &[(u32, &str, Option<u32>)] = &[
    (0, "Price", Some(24)),
    (1, "Name", Some(18)),
    (2, "Change", Some(7)),
    (3, "Percent Change", Some(22)),
    (4, "Open", Some(20)),
    (5, "High", Some(9)),
    (6, "Low", Some(10)),
    (7, "Market Cap", Some(17)),
    (8, "Volume", Some(25)),
    (9, "Yield", Some(12)),
    (10, "1-Year Target", Some(19)),
    (11, "52-Week High", Some(15)),
    (12, "52-Week Low", Some(16)),
    (15, "Avg. 3-Month Volume", Some(3)),
    (16, "Beta", Some(4)),
    (19, "Currency", Some(8)),
    (20, "Annual Dividend", Some(11)),
    (21, "EPS", Some(13)),
    (22, "Exchange", Some(14)),
    (23, "P/E Ratio", Some(21)),
    (24, "Previous Close", Some(23)),
    (25, "Symbol", Some(26)),
];

/// STOCKH's attribute codes (0 is the close; 5 and up give an error), N24.
pub const STOCKH_ARGS: &[(u32, &str, Option<u32>)] = &[(0, "Close", Some(23)), (1, "Open", Some(20)), (2, "High", Some(9)), (3, "Low", Some(10)), (4, "Volume", Some(25))];

/// An attribute's number from its name (any case).
pub fn stock_attribute(name: &str) -> Option<u32> {
    let n = name.trim().to_lowercase();
    STOCK_ATTRIBUTES.iter().find(|(a, _)| *a == n).map(|(_, k)| *k)
}

/// A date's day (days since 1970) as seconds since 2001-01-01, the remote data key's date.
pub fn date_key(days: i64) -> i64 {
    (days - 11_323) * 86_400
}

/// STOCK(symbol, attribute) / STOCKH(symbol, attribute, date): the document's stored quote.
fn stock(f: &FnDef, a: &[Value], values: &HashMap<(u32, u32), CellValue>, remote: &RemoteValues) -> Value {
    let one = |i: usize| -> Value {
        match a.get(i) {
            Some(Value::Cells(c)) if c.len() == 1 => cell_value(values, c[0]),
            Some(v) => v.clone(),
            None => Value::Err(format!("{} needs more arguments", f.name)),
        }
    };
    let symbol = text(&one(0), values).trim().to_uppercase();
    let attr = match one(1) {
        // a number is the attribute's place in Numbers' list
        Value::Num(x) if x >= 0.0 && x.fract() == 0.0 => {
            let args = if f.name == "STOCKH" { STOCKH_ARGS } else { STOCK_ARGS };
            args.iter().find(|(code, _, _)| *code as f64 == x).and_then(|(_, _, id)| *id)
        }
        Value::Num(_) => None,
        v => stock_attribute(&text(&v, values)),
    };
    let Some(attr) = attr else { return Value::Err(format!("{} doesn't know that attribute", f.name)) };
    let (func, date) = if f.name == "STOCKH" {
        // the date as DATE() gives it (text), or typed "2026-10-16" / "10/16/26"
        let t = text(&one(2), values);
        let parts: Vec<i64> = t.split(['/', '-']).filter_map(|p| p.trim().parse().ok()).collect();
        let (y, m, d) = match parts.as_slice() {
            [y, m, d] if *y > 31 => (*y, *m, *d),
            [m, d, y] => (if *y < 100 { 2000 + *y } else { *y }, *m, *d),
            _ => return Value::Err("STOCKH needs a date".into()),
        };
        (299, Some(date_key(days_from_civil(y, m, d))))
    } else {
        (298, None)
    };
    remote.get(&(func, symbol, attr, date)).cloned().unwrap_or_else(|| Value::Err("the quote hasn't been fetched yet".into()))
}

/// Evaluate a formula in (row, col).
pub fn eval(nodes: &[Node], row: u32, col: u32, values: &HashMap<(u32, u32), CellValue>) -> Value {
    eval_with(nodes, row, col, values, &RemoteValues::new())
}

/// Evaluate a formula in (row, col), with the document's stored quotes for STOCK / STOCKH.
pub fn eval_with(nodes: &[Node], row: u32, col: u32, values: &HashMap<(u32, u32), CellValue>, remote: &RemoteValues) -> Value {
    eval_tables(nodes, row, col, values, remote, &HashMap::new())
}

/// [`eval_with`] for a formula that reads other tables: `values` holds their cells too, each
/// table in its band of rows (`bands`: table uid -> band; see [`BAND_ROWS`]).
pub fn eval_tables(nodes: &[Node], row: u32, col: u32, values: &HashMap<(u32, u32), CellValue>, remote: &RemoteValues, bands: &HashMap<TableUid, u32>) -> Value {
    // a table that isn't there (deleted, or not given) makes the whole formula an error
    if nodes.iter().any(|n| matches!(n, Node::XRef { table, .. } | Node::XRange { table, .. } if !bands.contains_key(table))) {
        return Value::Err("the other table can't be found".into());
    }
    let band = |t: &TableUid, r: u32| -> Option<u32> { (r < BAND_ROWS).then_some(())?; r.checked_add(bands.get(t)?.checked_mul(BAND_ROWS)?) };
    let mut st: Vec<Value> = Vec::new();
    // thunks: the nodes of each are evaluated only when IF picks them
    let mut i = 0;
    let mut thunks: Vec<Vec<Node>> = Vec::new();
    while i < nodes.len() {
        let n = &nodes[i];
        i += 1;
        let v = match n {
            Node::BeginThunk => {
                let mut depth = 1;
                let st0 = i;
                while i < nodes.len() && depth > 0 {
                    match nodes[i] {
                        Node::BeginThunk => depth += 1,
                        Node::EndThunk => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                thunks.push(nodes[st0..i.saturating_sub(1)].to_vec());
                Value::Num(f64::from(thunks.len() as u32 - 1)) // placeholder: index of the thunk
            }
            Node::EndThunk => continue,
            Node::Num(x) => Value::Num(*x),
            Node::Str(s) => Value::Text(s.clone()),
            Node::Bool(b) => Value::Bool(*b),
            Node::Ref { row: r, col: c } => match (r.at(row), c.at(col)) {
                (Some(r), Some(c)) => Value::Cells(vec![(r, c)]),
                _ => Value::Err("the reference is outside the table".into()),
            },
            Node::Range { r0, c0, r1, c1 } => match (r0.at(row), r1.at(row), c0.at(col), c1.at(col)) {
                (Some(a), Some(b), Some(c), Some(d)) => {
                    let mut cells = Vec::new();
                    for r in a.min(b)..=a.max(b) {
                        for cc in c.min(d)..=c.max(d) {
                            cells.push((r, cc));
                        }
                    }
                    Value::Cells(cells)
                }
                _ => Value::Err("the range is outside the table".into()),
            },
            Node::XRef { table, row: r, col: c } => match (r.at(row).and_then(|r| band(table, r)), c.at(col)) {
                (Some(r), Some(c)) => Value::Cells(vec![(r, c)]),
                _ => Value::Err("the reference is outside the table".into()),
            },
            Node::XRange { table, r0, c0, r1, c1 } => match (r0.at(row).and_then(|r| band(table, r)), r1.at(row).and_then(|r| band(table, r)), c0.at(col), c1.at(col)) {
                (Some(a), Some(b), Some(c), Some(d)) => {
                    let mut cells = Vec::new();
                    for r in a.min(b)..=a.max(b) {
                        for cc in c.min(d)..=c.max(d) {
                            cells.push((r, cc));
                        }
                    }
                    Value::Cells(cells)
                }
                _ => Value::Err("the range is outside the table".into()),
            },
            Node::List(_) => continue,
            Node::Neg => {
                let a = scalar(st.pop().unwrap_or(Value::Num(0.0)), values);
                match a {
                    Value::Dur(d) => Value::Dur(-d),
                    a => num(&a, values).map(|x| Value::Num(-x)).unwrap_or_else(Value::Err),
                }
            }
            Node::Percent => {
                let a = st.pop().unwrap_or(Value::Num(0.0));
                num(&a, values).map(|x| Value::Num(x / 100.0)).unwrap_or_else(Value::Err)
            }
            Node::Bin(op) => {
                let b = scalar(st.pop().unwrap_or(Value::Num(0.0)), values);
                let a = scalar(st.pop().unwrap_or(Value::Num(0.0)), values);
                let r = (|| -> Result<Value, String> {
                    // dates and durations, as Numbers counts them: a date and a number of days or a
                    // duration make a date; a date from a date, a duration
                    match (op, &a, &b) {
                        (Op::Add, Value::Date(d), Value::Num(n)) | (Op::Add, Value::Num(n), Value::Date(d)) => return Ok(Value::Date(d + n * DAY)),
                        (Op::Add, Value::Date(d), Value::Dur(s)) | (Op::Add, Value::Dur(s), Value::Date(d)) => return Ok(Value::Date(d + s)),
                        (Op::Sub, Value::Date(d), Value::Num(n)) => return Ok(Value::Date(d - n * DAY)),
                        (Op::Sub, Value::Date(d), Value::Dur(s)) => return Ok(Value::Date(d - s)),
                        (Op::Sub, Value::Date(x), Value::Date(y)) => return Ok(Value::Dur(x - y)),
                        (Op::Sub, Value::Date(x), Value::Text(t)) => return Ok(Value::Dur(x - parse_date(t).ok_or(format!("“{t}” isn't a date"))?)),
                        (Op::Sub, Value::Text(t), Value::Date(y)) => return Ok(Value::Dur(parse_date(t).ok_or(format!("“{t}” isn't a date"))? - y)),
                        (Op::Add | Op::Sub, Value::Dur(x), Value::Dur(y)) => return Ok(Value::Dur(if matches!(op, Op::Add) { x + y } else { x - y })),
                        (Op::Add | Op::Sub, Value::Dur(x), Value::Num(n)) => return Ok(Value::Dur(if matches!(op, Op::Add) { x + n * DAY } else { x - n * DAY })),
                        (Op::Mul, Value::Dur(x), Value::Num(n)) | (Op::Mul, Value::Num(n), Value::Dur(x)) => return Ok(Value::Dur(x * n)),
                        (Op::Div, Value::Dur(x), Value::Num(n)) if *n != 0.0 => return Ok(Value::Dur(x / n)),
                        (Op::Div, Value::Dur(x), Value::Dur(y)) if *y != 0.0 => return Ok(Value::Num(x / y)),
                        (Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow, Value::Date(_), _) | (Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow, _, Value::Date(_)) => {
                            return Err("dates can only be added to or taken from (a number of days, a duration, another date)".into());
                        }
                        _ => {}
                    }
                    Ok(match op {
                        Op::Concat => Value::Text(text(&a, values) + &text(&b, values)),
                        Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                            // (a date against a date, or text that reads as one)
                            let as_dates = matches!(a, Value::Date(_)) || matches!(b, Value::Date(_));
                            let ord = match (num(&a, values), num(&b, values)) {
                                _ if as_dates => match (date_of(&a, values), date_of(&b, values)) {
                                    (Ok(x), Ok(y)) => x.partial_cmp(&y),
                                    _ => Some(text(&a, values).to_lowercase().cmp(&text(&b, values).to_lowercase())),
                                },
                                (Ok(x), Ok(y)) => x.partial_cmp(&y),
                                _ => Some(text(&a, values).to_lowercase().cmp(&text(&b, values).to_lowercase())),
                            };
                            let o = ord.ok_or("the values can't be compared")?;
                            Value::Bool(match op {
                                Op::Eq => o.is_eq(),
                                Op::Ne => o.is_ne(),
                                Op::Lt => o.is_lt(),
                                Op::Gt => o.is_gt(),
                                Op::Le => o.is_le(),
                                _ => o.is_ge(),
                            })
                        }
                        _ => {
                            let (x, y) = (num(&a, values)?, num(&b, values)?);
                            Value::Num(match op {
                                Op::Add => x + y,
                                Op::Sub => x - y,
                                Op::Mul => x * y,
                                Op::Div => {
                                    if y == 0.0 {
                                        return Err("division by zero".into());
                                    }
                                    x / y
                                }
                                _ => x.powf(y),
                            })
                        }
                    })
                })();
                r.unwrap_or_else(Value::Err)
            }
            Node::Func { index, args } => {
                let n = *args as usize;
                let at = st.len().saturating_sub(n);
                let a: Vec<Value> = st.split_off(at);
                let Some(f) = fn_by_index(*index) else { return Value::Err("an unknown function".into()) };
                if f.name == "IF" {
                    let cond = a.first().map(|c| num(c, values).map(|x| x != 0.0)).unwrap_or(Ok(false));
                    let pick = match cond {
                        Ok(true) => a.get(1),
                        Ok(false) => a.get(2),
                        Err(e) => return Value::Err(e),
                    };
                    match pick {
                        Some(Value::Num(k)) => {
                            let t = thunks.get(*k as usize).cloned().unwrap_or_default();
                            eval_tables(&t, row, col, values, remote, bands)
                        }
                        _ => Value::Bool(false),
                    }
                } else if f.name == "STOCK" || f.name == "STOCKH" {
                    stock(f, &a, values, remote)
                } else {
                    call(f, a, values)
                }
            }
        };
        st.push(v);
    }
    match st.pop() {
        Some(Value::Cells(c)) if c.len() == 1 => cell_value(values, c[0]),
        Some(Value::Cells(_)) => Value::Err("a formula can't show a whole range".into()),
        Some(v) => v,
        None => Value::Err("empty formula".into()),
    }
}

/// The cells a formula reads: single cells (Keynote's expanded edges) and ranges.
pub fn precedents(nodes: &[Node], row: u32, col: u32) -> (Vec<(u32, u32)>, Vec<(u32, u32, u32, u32)>) {
    let (mut cells, mut ranges) = (Vec::new(), Vec::new());
    for n in nodes {
        match n {
            Node::Ref { row: r, col: c } => {
                if let (Some(r), Some(c)) = (r.at(row), c.at(col)) {
                    cells.push((r, c));
                }
            }
            Node::Range { r0, c0, r1, c1 } => {
                if let (Some(a), Some(b), Some(c), Some(d)) = (r0.at(row), r1.at(row), c0.at(col), c1.at(col)) {
                    ranges.push((a.min(b), c.min(d), a.max(b), c.max(d)));
                }
            }
            _ => {}
        }
    }
    cells.sort();
    cells.dedup();
    (cells, ranges)
}

/// The cells a formula reads in other tables: (table, block, a single cell?).
pub fn cross_precedents(nodes: &[Node], row: u32, col: u32) -> Vec<(TableUid, (u32, u32, u32, u32), bool)> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            Node::XRef { table, row: r, col: c } => {
                if let (Some(r), Some(c)) = (r.at(row), c.at(col)) {
                    out.push((*table, (r, c, r, c), true));
                }
            }
            Node::XRange { table, r0, c0, r1, c1 } => {
                if let (Some(a), Some(b), Some(c), Some(d)) = (r0.at(row), r1.at(row), c0.at(col), c1.at(col)) {
                    out.push((*table, (a.min(b), c.min(d), a.max(b), c.max(d)), false));
                }
            }
            _ => {}
        }
    }
    out
}

// ------------------------------------------------------------------------------ as text

fn cell_name(r: u32, ra: bool, c: u32, ca: bool) -> String {
    let mut letters = String::new();
    let mut n = c + 1;
    while n > 0 {
        letters.insert(0, char::from(b'A' + ((n - 1) % 26) as u8));
        n = (n - 1) / 26;
    }
    format!("{}{letters}{}{}", if ca { "$" } else { "" }, if ra { "$" } else { "" }, r + 1)
}

/// The formula as Keynote shows it in the cell editor ("=B2×B3−B4").
pub fn to_text(nodes: &[Node], row: u32, col: u32) -> Option<String> {
    to_text_with(nodes, row, col, &|_| None)
}

/// [`to_text`], with other tables named by `name` ("Table 2", "Sheet 2::Table 1").
pub fn to_text_with(nodes: &[Node], row: u32, col: u32, name: &dyn Fn(TableUid) -> Option<String>) -> Option<String> {
    // (text, precedence of its outermost operator; 9 = atom)
    let mut st: Vec<(String, u8)> = Vec::new();
    let mut thunk_depth = 0;
    for n in nodes {
        match n {
            Node::BeginThunk => {
                thunk_depth += 1;
                continue;
            }
            Node::EndThunk => {
                thunk_depth -= 1;
                continue;
            }
            _ => {}
        }
        let _ = thunk_depth;
        let item = match n {
            Node::Num(v) => (plain(*v), 9),
            Node::Str(s) => (format!("\"{}\"", s.replace('"', "\"\"")), 9),
            Node::Bool(b) => (if *b { "TRUE" } else { "FALSE" }.to_string(), 9),
            Node::Ref { row: r, col: c } => (cell_name(r.at(row)?, r.abs, c.at(col)?, c.abs), 9),
            Node::Range { r0, c0, r1, c1 } => {
                let a = cell_name(r0.at(row)?, r0.abs, c0.at(col)?, c0.abs);
                let b = cell_name(r1.at(row)?, r1.abs, c1.at(col)?, c1.abs);
                (if a == b { a } else { format!("{a}:{b}") }, 9)
            }
            Node::XRef { table, row: r, col: c } => (format!("{}::{}", name(*table)?, cell_name(r.at(row)?, r.abs, c.at(col)?, c.abs)), 9),
            Node::XRange { table, r0, c0, r1, c1 } => {
                let a = cell_name(r0.at(row)?, r0.abs, c0.at(col)?, c0.abs);
                let b = cell_name(r1.at(row)?, r1.abs, c1.at(col)?, c1.abs);
                (format!("{}::{}", name(*table)?, if a == b { a } else { format!("{a}:{b}") }), 9)
            }
            Node::List(_) => {
                let (t, _) = st.pop()?;
                (format!("({t})"), 9)
            }
            Node::Neg => {
                let (t, p) = st.pop()?;
                (if p < 9 { format!("−({t})") } else { format!("−{t}") }, 8)
            }
            Node::Percent => {
                let (t, _) = st.pop()?;
                (format!("{t}%"), 9)
            }
            Node::Bin(op) => {
                let (b, _) = st.pop()?;
                let (a, _) = st.pop()?;
                (format!("{a}{}{b}", op.text()), op.prec())
            }
            Node::Func { index, args } => {
                let f = fn_by_index(*index)?;
                let at = st.len().checked_sub(*args as usize)?;
                let a: Vec<String> = st.split_off(at).into_iter().map(|x| x.0).collect();
                (format!("{}({})", f.name, a.join(", ")), 9)
            }
            Node::BeginThunk | Node::EndThunk => unreachable!(),
        };
        st.push(item);
    }
    let (t, _) = st.pop()?;
    st.is_empty().then(|| format!("={t}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A2 = 3/9/2027, A3 = 3/20/2027 7:30 PM, A4 = 12/31/2026, B2 = 2 days as a duration (issue #31).
    fn date_vals() -> HashMap<(u32, u32), CellValue> {
        let d = |y, m, dd| date_from_days(days_from_civil(y, m, dd));
        HashMap::from([
            ((1, 0), CellValue::Date(d(2027, 3, 9))),
            ((2, 0), CellValue::Date(d(2027, 3, 20) + 19.5 * 3600.0)),
            ((3, 0), CellValue::Date(d(2026, 12, 31))),
            ((1, 1), CellValue::Duration(2.0 * DAY)),
            ((1, 2), CellValue::Text("3/1/2027".into())),
        ])
    }

    fn ev(f: &str, v: &HashMap<(u32, u32), CellValue>) -> Value {
        eval(&parse(f, 9, 5).unwrap_or_else(|e| panic!("{f} doesn't parse: {e:?}")), 9, 5, v)
    }

    #[test]
    fn dates_in_formulas() {
        let v = date_vals();
        let d = |y, m, dd| Value::Date(date_from_days(days_from_civil(y, m, dd)));
        let num = |x: f64| Value::Num(x);
        let cases: Vec<(&str, Value)> = vec![
            // a date cell is a date, not 0
            ("=A2", d(2027, 3, 9)),
            ("=YEAR(A2)", num(2027.0)),
            ("=MONTH(A2)", num(3.0)),
            ("=DAY(A2)", num(9.0)),
            ("=HOUR(A3)", num(19.0)),
            ("=MINUTE(A3)", num(30.0)),
            // dates and numbers of days, durations
            ("=A2+7", d(2027, 3, 16)),
            ("=7+A2", d(2027, 3, 16)),
            ("=A2-9", d(2027, 2, 28)),
            ("=A2+B2", d(2027, 3, 11)),
            ("=A2-A4", Value::Dur(68.0 * DAY)),
            ("=A2-C2", Value::Dur(8.0 * DAY)),
            ("=DUR2DAYS(A2-A4)", num(68.0)),
            ("=B2*3", Value::Dur(6.0 * DAY)),
            // comparing
            ("=A2>A4", Value::Bool(true)),
            ("=A2=DATE(2027,3,9)", Value::Bool(true)),
            ("=A2>\"3/1/2027\"", Value::Bool(true)),
            ("=IF(A3>A2,\"later\",\"earlier\")", Value::Text("later".into())),
            // date functions
            ("=DATE(2027,14,1)", d(2028, 2, 1)),
            ("=DATE(2027,3,0)", d(2027, 2, 28)),
            ("=DAYS(A2,A4)", num(68.0)),
            ("=DATEDIF(A4,A2,\"D\")", num(68.0)),
            ("=DATEDIF(A4,A2,\"M\")", num(2.0)),
            ("=DATEDIF(A4,A2,\"MD\")", num(9.0)),
            ("=DATEDIF(DATE(2000,5,20),A2,\"Y\")", num(26.0)),
            ("=EDATE(DATE(2027,1,31),1)", d(2027, 2, 28)),
            ("=EOMONTH(A2,0)", d(2027, 3, 31)),
            ("=EOMONTH(A2,-1)", d(2027, 2, 28)),
            ("=WEEKDAY(A2)", num(3.0)),
            ("=WEEKDAY(A2,2)", num(2.0)),
            ("=NETWORKDAYS(DATE(2027,3,1),DATE(2027,3,12))", num(10.0)),
            ("=DATEVALUE(\"March 9, 2027\")", d(2027, 3, 9)),
            ("=YEAR(\"2027-03-09\")", num(2027.0)),
            ("=MAX(A2:A4)", Value::Date(date_from_days(days_from_civil(2027, 3, 20)) + 19.5 * 3600.0)),
            ("=MIN(A2:A4)", d(2026, 12, 31)),
            ("=COUNTIF(A2:A4,\">1/1/2027\")", num(2.0)),
            ("=\"Due \"&A2", Value::Text("Due 3/9/27".into())),
        ];
        for (f, want) in cases {
            assert_eq!(ev(f, &v), want, "{f}");
        }
        // a date can't be multiplied
        assert!(matches!(ev("=A2*2", &v), Value::Err(_)));
        assert!(matches!(ev("=YEAR(\"soon\")", &v), Value::Err(_)));
        // TODAY is a date at midnight, NOW one with the time
        match (ev("=TODAY()", &v), ev("=NOW()", &v)) {
            (Value::Date(t), Value::Date(n)) => assert!(t <= n && n - t < DAY && t % DAY == 0.0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn dates_written_out() {
        let d = |y, m, dd| Some(date_from_days(days_from_civil(y, m, dd)));
        assert_eq!(parse_date("3/9/27"), d(2027, 3, 9));
        assert_eq!(parse_date("2027-03-09"), d(2027, 3, 9));
        assert_eq!(parse_date("Mar 9, 2027"), d(2027, 3, 9));
        assert_eq!(parse_date("9 March 2027"), d(2027, 3, 9));
        assert_eq!(parse_date("3/9/2027 7:30 PM"), d(2027, 3, 9).map(|x| x + 19.5 * 3600.0));
        assert_eq!(parse_date("2/30/2027"), None);
        assert_eq!(parse_date("hello"), None);
        assert_eq!(parse_date("12"), None);
    }

    fn vals() -> HashMap<(u32, u32), CellValue> {
        // B2:B4 = 2, 3, 5 (the Mac's R30 table)
        [((1, 1), 2.0), ((2, 1), 3.0), ((3, 1), 5.0)].into_iter().map(|(k, v)| (k, CellValue::Number(v))).collect()
    }

    #[test]
    fn r30_formulas_parse_and_evaluate_like_keynote() {
        let v = vals();
        let cases: &[(&str, u32, Value)] = &[
            ("=B2+B3", 1, Value::Num(5.0)),
            ("=B2*B3-B4", 2, Value::Num(1.0)),
            ("=(B2+B3)/B4", 3, Value::Num(1.0)),
            ("=B2^2", 4, Value::Num(4.0)),
            ("=SUM(B2:B4)*2", 5, Value::Num(20.0)),
            ("=ROUND(B2/B3,2)", 6, Value::Num(0.67)),
            ("=IF(B2>B3,\"yes\",\"no\")", 7, Value::Text("no".into())),
            ("=B2&\" items\"", 8, Value::Text("2 items".into())),
            ("=ABS(-5)", 9, Value::Num(5.0)),
            ("=AVERAGE(B2,B4)", 10, Value::Num(3.5)),
            ("=B2%", 11, Value::Num(0.02)),
            ("=COUNTA(B2:B4)", 12, Value::Num(3.0)),
        ];
        for (t, row, want) in cases {
            let n = parse(t, *row, 2).unwrap_or_else(|e| panic!("{t}: {e}"));
            assert_eq!(&eval(&n, *row, 2, &v), want, "{t}");
        }
        // node shapes from the Mac's dump
        assert_eq!(parse("=(B2+B3)/B4", 3, 2).unwrap().iter().filter(|n| matches!(n, Node::List(1))).count(), 1);
        assert_eq!(parse("=ABS(-5)", 9, 2).unwrap(), vec![Node::Num(5.0), Node::Neg, Node::Func { index: 1, args: 1 }]);
        assert_eq!(
            parse("=IF(B2>B3,\"yes\",\"no\")", 7, 2).unwrap(),
            vec![
                Node::Ref { row: Coord { v: -6, abs: false }, col: Coord { v: -1, abs: false } },
                Node::Ref { row: Coord { v: -5, abs: false }, col: Coord { v: -1, abs: false } },
                Node::Bin(Op::Gt),
                Node::BeginThunk,
                Node::Str("yes".into()),
                Node::EndThunk,
                Node::BeginThunk,
                Node::Str("no".into()),
                Node::EndThunk,
                Node::Func { index: 62, args: 3 },
            ]
        );
        assert_eq!(decimal_parts(2.0), (2, 3476778912330022912));
    }

    #[test]
    fn written_back_as_keynote_shows_it() {
        for (t, shown) in [("=B2*B3-B4", "=B2×B3−B4"), ("=(B2+B3)/B4", "=(B2+B3)÷B4"), ("=SUM(B2:B4)*2", "=SUM(B2:B4)×2"), ("=IF(B2>B3,\"yes\",\"no\")", "=IF(B2>B3, \"yes\", \"no\")")] {
            let n = parse(t, 4, 2).unwrap();
            assert_eq!(to_text(&n, 4, 2).as_deref(), Some(shown), "{t}");
            assert_eq!(parse(shown, 4, 2).unwrap(), n, "{shown} parses back the same");
        }
    }

    /// Every Keynote / Numbers function parses and is stored with its TSCE index (N1), also
    /// the ones Keydeck doesn't compute; ids checked against Keynote's file take precedence.
    #[test]
    fn all_functions_known() {
        assert_eq!(fn_by_name("XLOOKUP").map(|f| f.index), crate::functions_all::ALL_FUNCTIONS.iter().find(|f| f.0 == "XLOOKUP").map(|f| f.1));
        // (the same as Keynote's own file, R31)
        assert_eq!(fn_by_name("today").map(|f| f.index), Some(154));
        assert_eq!(fn_by_name("UPPER").map(|f| f.index), Some(158));
        assert_eq!(fn_by_name("CEILING").map(|f| f.index), Some(17));
        assert_eq!(fn_by_name("SUM").map(|f| f.index), Some(168));
        assert_eq!(fn_by_name("XLOOKUP").map(|f| f.index), Some(314));
        assert_eq!(fn_by_name("NETWORKDAYS").map(|f| f.index), Some(260));
        let n = parse("=NETWORKDAYS(B2,B3)", 4, 2).unwrap();
        assert_eq!(to_text(&n, 4, 2).as_deref(), Some("=NETWORKDAYS(B2, B3)"));
        assert!(crate::functions_all::ALL_FUNCTIONS.len() >= 350);
    }

    /// A reference into another table ("Table 2::B2", Numbers sample 10) is read as that
    /// table's cell, never as one of this table's; without its table id it isn't read at all.
    #[test]
    fn cross_table_reference_read() {
        let nodes = parse("=B2*2", 1, 1).unwrap();
        let mut f = Msg::new("TSCE.FormulaArchive");
        write_nodes(&nodes, &mut f);
        assert!(read_nodes(&f).is_some());
        let n = f.msg_mut("AST_node_array").unwrap().msgs_mut("AST_node").find(|n| n.enum_name("AST_node_type") == Some("CELL_REFERENCE_NODE")).unwrap();
        n.msg_mut_or_create("AST_cross_table_reference_extra_info");
        assert!(read_nodes(&f).is_none());
        // sample 10's T2: uuid_w0..w3 635685048, 843687607, 514585988, 2438925742
        let id = f.msg_mut("AST_node_array").unwrap().msgs_mut("AST_node").next().unwrap().msg_mut_or_create("AST_cross_table_reference_extra_info").msg_mut_or_create("table_id");
        for (k, v) in [("uuid_w0", 635685048), ("uuid_w1", 843687607), ("uuid_w2", 514585988), ("uuid_w3", 2438925742)] {
            id.set_u64(k, v);
        }
        let t = (3623610680741185720, 10475106299777119620);
        let zero = Coord { v: 0, abs: false };
        assert_eq!(read_nodes(&f).unwrap()[0], Node::XRef { table: t, row: zero, col: zero });
    }

    /// Typed references into other tables: names with spaces, any case, a sheet first or not,
    /// ranges, mixed with this table's cells; stored with the table's uid and read back the same.
    #[test]
    fn cross_table_parse_store_and_evaluate() {
        let (t2, s2t1) = ((7, 8), (9, 10));
        let tables = |sheet: Option<&str>, name: &str| -> Result<TableUid, String> {
            match (sheet.map(str::to_lowercase).as_deref(), name.to_lowercase().as_str()) {
                (None, "table 2") => Ok(t2),
                (Some("sheet 2"), "table 1") => Ok(s2t1),
                (None, "q1-sales") => Ok(s2t1),
                _ => Err(format!("there's no table named “{name}”")),
            }
        };
        let names = |t: TableUid| Some(if t == t2 { "Table 2".to_string() } else { "Sheet 2::Table 1".to_string() });
        // own table: B2..B4 = 2, 3, 5; Table 2 (band 1): B2..B5 = 1..4; Sheet 2::Table 1 (band 2): C3 = 10
        let mut v = vals();
        for (r, x) in [(1, 1.0), (2, 2.0), (3, 3.0), (4, 4.0)] {
            v.insert((r + BAND_ROWS, 1), CellValue::Number(x));
        }
        v.insert((2 + 2 * BAND_ROWS, 2), CellValue::Number(10.0));
        let bands: HashMap<TableUid, u32> = [(t2, 1), (s2t1, 2)].into_iter().collect();
        let cases: &[(&str, &str, Value)] = &[
            ("=Table 2::B2", "=Table 2::B2", Value::Num(1.0)),
            ("=SUM(table 2::B2:B5)", "=SUM(Table 2::B2:B5)", Value::Num(10.0)),
            ("=Sheet 2::Table 1::C3*2", "=Sheet 2::Table 1::C3×2", Value::Num(20.0)),
            ("=B2+Table 2::B2", "=B2+Table 2::B2", Value::Num(3.0)),
            ("=SUM(B2:B4, Table 2::$B$2:Table 2::$B$3)", "=SUM(B2:B4, Table 2::$B$2:$B$3)", Value::Num(13.0)),
            ("='Q1-Sales'::C3", "=Sheet 2::Table 1::C3", Value::Num(10.0)),
        ];
        for (typed, shown, want) in cases {
            let n = parse_in(typed, 6, 3, &tables).unwrap_or_else(|e| panic!("{typed}: {e}"));
            assert_eq!(&eval_tables(&n, 6, 3, &v, &RemoteValues::new(), &bands), want, "{typed}");
            assert_eq!(to_text_with(&n, 6, 3, &names).as_deref(), Some(*shown), "{typed}");
            let mut f = Msg::new("TSCE.FormulaArchive");
            write_nodes(&n, &mut f);
            assert_eq!(read_nodes(&f).as_ref(), Some(&n), "{typed} round trip");
            // without the other tables: an error, never this table's cells
            assert!(matches!(eval(&n, 6, 3, &v), Value::Err(_)), "{typed}");
        }
        // stored as Numbers does: the same offsets plus the table's uid
        let n = parse_in("=Table 2::B2", 1, 1, &tables).unwrap();
        let mut f = Msg::new("TSCE.FormulaArchive");
        write_nodes(&n, &mut f);
        let node = f.msg("AST_node_array").unwrap().msgs("AST_node").next().unwrap();
        assert_eq!(node.msg("AST_row").and_then(|r| r.i64("row")), Some(0));
        assert_eq!(cross_uid(node), Some(t2));
        assert_eq!(cross_precedents(&n, 1, 1), vec![(t2, (1, 1, 1, 1), true)]);
        assert!(precedents(&n, 1, 1).0.is_empty());
        // unknown names and bad shapes are reported
        assert!(parse_in("=Table 9::B2", 1, 1, &tables).unwrap_err().contains("Table 9"));
        assert!(parse("=Table 2::B2", 1, 1).is_err());
        assert!(parse_in("=Table 2::", 1, 1, &tables).is_err());
        assert!(parse_in("=Table 2::B2:Sheet 2::Table 1::B3", 1, 1, &tables).is_err());
        // names only end at operators: plain formulas are unchanged
        assert_eq!(name_part(&"Table 2::B2".chars().collect::<Vec<_>>(), 0), Some(("Table 2".into(), 9)));
        assert_eq!(name_part(&"A1:B2".chars().collect::<Vec<_>>(), 0), None);
        assert_eq!(quote_name("Q1-Sales"), "'Q1-Sales'");
        assert_eq!(quote_name("Table 2"), "Table 2");
    }
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}
