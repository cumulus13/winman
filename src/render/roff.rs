//! roff renderer: `man(7)` macros (groff_man) plus a practical subset of `mdoc(7)`.
//!
//! Not a full troff: it implements the macros, escapes, conditionals (`.if/.ie/.el`), string
//! definitions and `.de` skipping that real-world man pages use, and ignores layout requests.

use super::theme::Theme;
use super::wrap::{split_line, split_on_newline, wrap};
use super::{spaces, spans_width, text_width, Line, Span, Style};
use std::collections::{HashMap, VecDeque};

const BASE: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Font {
    R,
    B,
    I,
    BI,
    C,
}

#[derive(Default, Clone)]
struct Title {
    name: String,
    sec: String,
    date: String,
    source: String,
    manual: String,
}

#[derive(Clone)]
struct MList {
    kind: String,
    hang: usize,
    count: u32,
}

struct R<'a> {
    th: &'a Theme,
    width: usize,
    out: Vec<Line>,
    q: VecDeque<String>,
    strings: HashMap<String, String>,
    title: Option<Title>,
    body: Vec<Span>,
    tag: Option<Vec<Span>>,
    hang_active: usize,
    rs: Vec<usize>,
    nofill: bool,
    code_mode: bool,
    pending_font: Option<Font>,
    pending_tp: u8,
    pending_heading: Option<u8>,
    ie: Vec<bool>,
    join_next: bool,
    last_blank: bool,
    link: Option<(String, usize)>,
    mdoc: bool,
    section: String,
    nm: String,
    lists: Vec<MList>,
    in_tbl: bool,
}

pub fn parse_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inq = false;
    let mut has = false;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if inq {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    cur.push('"');
                    it.next();
                } else {
                    inq = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            inq = true;
            has = true;
        } else if c.is_whitespace() {
            if has || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                has = false;
            }
        } else {
            cur.push(c);
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn read_name(chars: &[char], i: &mut usize) -> String {
    if *i >= chars.len() {
        return String::new();
    }
    if chars[*i] == '(' {
        *i += 1;
        let s: String = chars.iter().skip(*i).take(2).collect();
        *i += s.chars().count();
        s
    } else if chars[*i] == '[' {
        *i += 1;
        let mut s = String::new();
        while *i < chars.len() && chars[*i] != ']' {
            s.push(chars[*i]);
            *i += 1;
        }
        *i += 1;
        s
    } else {
        let s = chars[*i].to_string();
        *i += 1;
        s
    }
}

fn special(name: &str) -> String {
    let s = match name {
        "-" | "hy" | "mi" => "-",
        "em" => "—",
        "en" => "–",
        "co" => "©",
        "rg" => "®",
        "tm" => "™",
        "bu" => "•",
        "aq" => "'",
        "dq" => "\"",
        "lq" | "Lq" => "“",
        "rq" | "Rq" => "”",
        "oq" => "‘",
        "cq" => "’",
        "ga" | "`" => "`",
        "aa" => "'",
        "ti" => "~",
        "ha" => "^",
        "sl" => "/",
        "rs" => "\\",
        "lB" => "[",
        "rB" => "]",
        "lC" => "{",
        "rC" => "}",
        "->" => "→",
        "<-" => "←",
        "ua" => "↑",
        "da" => "↓",
        "<=" => "≤",
        ">=" => "≥",
        "!=" => "≠",
        "pm" => "±",
        "mu" => "×",
        "di" => "÷",
        "de" => "°",
        "ct" => "¢",
        "Do" => "$",
        "Eu" | "eu" => "€",
        "Po" => "£",
        "Ye" => "¥",
        "sc" => "§",
        "dg" => "†",
        "ff" => "ff",
        "fi" => "fi",
        "fl" => "fl",
        "Fi" => "ffi",
        "Fl" => "ffl",
        "ba" | "or" | "bv" => "|",
        "br" => "│",
        "ul" | "ru" => "_",
        "oe" => "œ",
        "ss" => "ß",
        "a-" => "¯",
        "ap" => "~",
        "ci" => "○",
        "sq" => "□",
        "pc" => "·",
        "*" => "*",
        "es" => "∅",
        "if" => "∞",
        "sr" => "√",
        "Ah" => "ℵ",
        _ => "",
    };
    if !s.is_empty() {
        return s.to_string();
    }
    if let Some(h) = name.strip_prefix('u') {
        if let Some(c) = u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
            return c.to_string();
        }
    }
    String::new()
}

fn parse_len(s: &str) -> Option<usize> {
    let s = s.trim();
    let num: String = s
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if num.is_empty() {
        return None;
    }
    let v: f32 = num.parse().ok()?;
    let unit = s[num.len()..].chars().next();
    let v = if unit == Some('i') { v * 8.0 } else { v };
    Some((v.round() as usize).clamp(1, 24))
}

fn is_callable_mdoc(n: &str) -> bool {
    matches!(
        n,
        "Fl" | "Ar"
            | "Cm"
            | "Ic"
            | "Pa"
            | "Em"
            | "Sy"
            | "Va"
            | "Ev"
            | "Dv"
            | "Li"
            | "Ql"
            | "Op"
            | "Oo"
            | "Oc"
            | "Xr"
            | "Ns"
            | "Dq"
            | "Sq"
            | "Pq"
            | "Qq"
            | "Bq"
            | "Aq"
            | "Brq"
            | "Sx"
            | "Ad"
            | "Fa"
            | "Er"
            | "Lk"
            | "Nm"
            | "Pf"
            | "Ta"
            | "Ux"
            | "Bx"
            | "Nx"
            | "Fx"
            | "Ox"
            | "Dx"
            | "At"
            | "Mt"
            | "No"
            | "Fn"
            | "Ft"
            | "In"
            | "Cd"
            | "Ms"
            | "An"
            | "Tn"
            | "Ap"
    )
}

fn is_closing_punct(s: &str) -> bool {
    matches!(s, "." | "," | ";" | ":" | ")" | "]" | "?" | "!" | "}")
}

impl<'a> R<'a> {
    fn fstyle(&self, f: Font) -> Style {
        let th = self.th;
        match f {
            Font::R => th.text,
            Font::B => th.bold,
            Font::I => th.italic,
            Font::BI => th.bold.merge(th.italic),
            Font::C => th.code,
        }
    }

    fn flush_buf(&self, out: &mut Vec<Span>, buf: &mut String, font: Font) {
        if !buf.is_empty() {
            out.push(Span::new(std::mem::take(buf), self.fstyle(font)));
        }
    }

    fn unescape(&mut self, s: &str, base: Font) -> Vec<Span> {
        let chars: Vec<char> = s.chars().collect();
        let mut i = 0;
        let mut font = base;
        let mut prev = base;
        let mut out: Vec<Span> = Vec::new();
        let mut buf = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c != '\\' {
                buf.push(c);
                i += 1;
                continue;
            }
            i += 1;
            if i >= chars.len() {
                break;
            }
            let e = chars[i];
            i += 1;
            match e {
                'f' => {
                    self.flush_buf(&mut out, &mut buf, font);
                    let name = read_name(&chars, &mut i);
                    if name == "P" || name.is_empty() {
                        std::mem::swap(&mut font, &mut prev);
                    } else {
                        prev = font;
                        font = match name.as_str() {
                            "B" | "2" | "CB" => {
                                if name == "CB" {
                                    Font::C
                                } else {
                                    Font::B
                                }
                            }
                            "I" | "3" => Font::I,
                            "BI" | "4" => Font::BI,
                            "CW" | "CR" | "C" | "CO" | "CI" => Font::C,
                            _ => base_regular(base),
                        };
                    }
                }
                '(' => {
                    let n: String = chars.iter().skip(i).take(2).collect();
                    i += n.chars().count();
                    buf.push_str(&special(&n));
                }
                '[' => {
                    let mut n = String::new();
                    while i < chars.len() && chars[i] != ']' {
                        n.push(chars[i]);
                        i += 1;
                    }
                    i += 1;
                    buf.push_str(&special(n.split_whitespace().next().unwrap_or("")));
                }
                '*' => {
                    let n = read_name(&chars, &mut i);
                    let v = self.strings.get(&n).cloned().unwrap_or_else(|| {
                        match n.as_str() {
                            "R" => "®",
                            "Tm" => "™",
                            "lq" => "“",
                            "rq" => "”",
                            _ => "",
                        }
                        .to_string()
                    });
                    buf.push_str(&v);
                }
                'n' => {
                    let _ = read_name(&chars, &mut i);
                }
                's' => {
                    if i < chars.len() && chars[i] == '[' {
                        let _ = read_name(&chars, &mut i);
                    } else {
                        if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                            i += 1;
                        }
                        let mut n = 0;
                        while i < chars.len() && chars[i].is_ascii_digit() && n < 2 {
                            i += 1;
                            n += 1;
                        }
                    }
                }
                'm' | 'M' | 'O' | 'V' | '$' | 'g' => {
                    if e == '$' {
                        i += 1;
                    } else {
                        let _ = read_name(&chars, &mut i);
                    }
                }
                'h' | 'v' | 'l' | 'L' | 'x' | 'o' | 'w' | 'b' | 'z' | 'Z' | 'X' | 'Y' | 'S'
                | 'H' | 'D' | 'C' => {
                    if i < chars.len() {
                        let d = chars[i];
                        i += 1;
                        while i < chars.len() && chars[i] != d {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                'N' => {
                    if i < chars.len() {
                        let d = chars[i];
                        i += 1;
                        let mut n = String::new();
                        while i < chars.len() && chars[i] != d {
                            n.push(chars[i]);
                            i += 1;
                        }
                        i += 1;
                        if let Some(ch) = n.parse::<u32>().ok().and_then(char::from_u32) {
                            buf.push(ch);
                        }
                    }
                }
                'c' => self.join_next = true,
                '"' | '#' => break,
                'e' | 'E' | '\\' => buf.push('\\'),
                '-' => buf.push('-'),
                '.' => buf.push('.'),
                '\'' => buf.push('\''),
                '`' => buf.push('`'),
                ' ' | '~' => buf.push('\u{a0}'),
                '0' => buf.push(' '),
                '&' | '|' | '^' | '/' | ',' | ':' | '%' | '{' | '}' | '!' | '?' | 'p' | 'r'
                | 'u' | 'd' | 't' | 'a' => {}
                other => buf.push(other),
            }
        }
        self.flush_buf(&mut out, &mut buf, font);
        out
    }

    fn plain_text(&mut self, s: &str) -> String {
        self.unescape(s, Font::R)
            .iter()
            .map(|x| x.text.as_str())
            .collect()
    }

    fn last_is_blank(&self) -> bool {
        self.out.is_empty() || self.last_blank
    }

    fn gap(&mut self) {
        if !self.last_is_blank() {
            self.out.push(Vec::new());
            self.last_blank = true;
        }
    }

    fn push_line(&mut self, l: Line) {
        self.last_blank = l.is_empty();
        self.out.push(l);
    }

    fn rs_total(&self) -> usize {
        self.rs.iter().sum()
    }

    fn flush(&mut self) {
        let body = std::mem::take(&mut self.body);
        let tag = self.tag.take();
        if self.pending_tp == 2 {
            self.pending_tp = 0;
        }
        let has_text = body.iter().any(|s| !s.text.trim().is_empty());
        if !has_text && tag.is_none() && !(self.nofill && !body.is_empty()) {
            return;
        }
        let base = BASE + self.rs_total();
        let width = self.width;
        if self.nofill {
            let mut lines = split_on_newline(&body);
            while lines
                .last()
                .is_some_and(|l| l.iter().all(|s| s.text.trim().is_empty()))
            {
                lines.pop();
            }
            let ind = base + self.hang_active;
            for l in lines {
                if l.iter().all(|s| s.text.is_empty()) {
                    self.push_line(Vec::new());
                    continue;
                }
                for sub in split_line(&l, width.saturating_sub(ind)) {
                    let mut row = vec![spaces(ind)];
                    row.extend(sub);
                    self.push_line(row);
                }
            }
            return;
        }
        match tag {
            Some(t) => {
                let tw = spans_width(&t);
                let hang = self.hang_active.max(1);
                let body_ind = base + hang;
                let rest = vec![spaces(body_ind)];
                if !has_text {
                    let mut row = vec![spaces(base)];
                    row.extend(t);
                    self.push_line(row);
                } else if tw < hang {
                    let mut first = vec![spaces(base)];
                    first.extend(t);
                    first.push(spaces(hang - tw));
                    for l in wrap(&body, width, &first, &rest) {
                        self.push_line(l);
                    }
                } else {
                    let mut row = vec![spaces(base)];
                    row.extend(t);
                    for sub in split_line(&row, width) {
                        self.push_line(sub);
                    }
                    for l in wrap(&body, width, &rest, &rest) {
                        self.push_line(l);
                    }
                }
            }
            None => {
                let ind = base + self.hang_active;
                let p = vec![spaces(ind)];
                for l in wrap(&body, width, &p, &p) {
                    self.push_line(l);
                }
            }
        }
    }

    fn heading(&mut self, level: u8, text: &str) {
        self.flush();
        self.gap();
        let st = if level == 1 { self.th.h1 } else { self.th.h2 };
        let ind = if level == 1 { 0 } else { 2 };
        let mut row = Vec::new();
        if ind > 0 {
            row.push(spaces(ind));
        }
        row.push(Span::new(text.to_string(), st));
        self.push_line(row);
        self.last_blank = true; // body follows the heading directly
        self.hang_active = 0;
        self.nofill = false;
        self.code_mode = false;
        self.rs.clear();
        self.pending_tp = 0;
        self.lists.clear();
        if level == 1 {
            self.section = text.to_string();
        }
    }

    fn append(&mut self, spans: Vec<Span>) {
        self.body.extend(spans);
        if self.join_next {
            self.join_next = false;
        } else if self.nofill {
            self.body.push(Span::plain("\n"));
        } else {
            self.body.push(Span::plain(" "));
        }
    }

    fn text(&mut self, line: &str) {
        let line = if self.in_tbl {
            line.replace('\t', "   ")
        } else {
            line.to_string()
        };
        if self.in_tbl {
            let t = line.trim();
            if t == "T{" || t == "T}" {
                return;
            }
            if t == "_" || t == "=" {
                self.body.push(Span::new("────────────", self.th.dim));
                self.body.push(Span::plain("\n"));
                return;
            }
        }
        if line.trim().is_empty() {
            if self.nofill {
                self.body.push(Span::plain("\n"));
            } else if self.pending_tp == 0 {
                self.flush();
                self.gap();
            }
            return;
        }
        if let Some(level) = self.pending_heading.take() {
            let t = self.plain_text(&line);
            let t = t.trim().to_string();
            self.heading(level, &t);
            return;
        }
        let base = if let Some(f) = self.pending_font.take() {
            f
        } else if self.code_mode {
            Font::C
        } else {
            Font::R
        };
        let spans = self.unescape(&line, base);
        if self.pending_tp == 1 {
            let mut t = spans;
            while t.last().is_some_and(|s| s.text.trim().is_empty()) {
                t.pop();
            }
            self.tag = Some(t);
            self.pending_tp = 2;
            return;
        }
        self.append(spans);
    }

    fn font_text(&mut self, args: &[String], f: Font) {
        let joined = args.join(" ");
        let sp = self.unescape(&joined, f);
        self.append(sp);
    }

    fn alt(&mut self, args: &[String], fonts: [Font; 2]) {
        let mut out = Vec::new();
        for (i, a) in args.iter().enumerate() {
            out.extend(self.unescape(a, fonts[i % 2]));
        }
        self.append(out);
    }

    // ---------- conditionals ----------

    fn eval_expr(e: &str) -> bool {
        if e.starts_with("\\n") {
            return e.contains(".g");
        }
        if let Ok(n) = e.parse::<f64>() {
            return n > 0.0;
        }
        for op in [">=", "<=", "==", ">", "<", "="] {
            if let Some(i) = e.find(op) {
                if let (Ok(a), Ok(b)) = (e[..i].parse::<f64>(), e[i + op.len()..].parse::<f64>()) {
                    return match op {
                        ">=" => a >= b,
                        "<=" => a <= b,
                        ">" => a > b,
                        "<" => a < b,
                        _ => (a - b).abs() < f64::EPSILON,
                    };
                }
            }
        }
        false
    }

    fn parse_cond(s: &str) -> (bool, String) {
        let s = s.trim_start();
        let (neg, s) = match s.strip_prefix('!') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let boundary =
            |r: &str| r.is_empty() || r.starts_with(char::is_whitespace) || r.starts_with("\\{");
        let (val, rest): (bool, &str) = if s.starts_with('n') && boundary(&s[1..]) {
            (true, &s[1..])
        } else if (s.starts_with('t') || s.starts_with('o') || s.starts_with('v'))
            && boundary(&s[1..])
        {
            (false, &s[1..])
        } else if s.starts_with('e') && boundary(&s[1..]) {
            (true, &s[1..])
        } else if let Some(r) = s.strip_prefix('\'') {
            let mut parts = r.splitn(3, '\'');
            let a = parts.next().unwrap_or("");
            let b = parts.next().unwrap_or("");
            (a == b, parts.next().unwrap_or(""))
        } else {
            let mut end = s.find(char::is_whitespace).unwrap_or(s.len());
            if let Some(k) = s.find("\\{") {
                end = end.min(k);
            }
            (Self::eval_expr(&s[..end]), &s[end..])
        };
        (val ^ neg, rest.trim_start().to_string())
    }

    fn cond(&mut self, rest: &str, forced: Option<bool>, is_ie: bool) {
        let (val, body) = match forced {
            Some(b) => (b, rest.trim_start().to_string()),
            None => Self::parse_cond(rest),
        };
        if is_ie {
            self.ie.push(val);
        }
        if let Some(inner) = body.strip_prefix("\\{") {
            let inner = inner.trim();
            if val {
                if !inner.is_empty() {
                    self.q.push_front(inner.to_string());
                }
            } else {
                let mut depth = 1i32 + inner.matches("\\{").count() as i32
                    - inner.matches("\\}").count() as i32;
                while depth > 0 {
                    match self.q.pop_front() {
                        Some(l) => {
                            depth +=
                                l.matches("\\{").count() as i32 - l.matches("\\}").count() as i32
                        }
                        None => break,
                    }
                }
            }
        } else if val && !body.is_empty() {
            self.q.push_front(body);
        }
    }

    // ---------- man(7) macros ----------

    fn control(&mut self, line: &str) {
        let s = line[1..].trim_start();
        if s.starts_with("\\\"") || s.starts_with("\\#") || s.is_empty() {
            return;
        }
        let (name, rest) = match s.find(char::is_whitespace) {
            Some(i) => (&s[..i], s[i..].trim_start()),
            None => (s, ""),
        };
        let name = name.to_string();
        let rest = rest.to_string();
        let args = parse_args(&rest);

        let inline_macro = matches!(
            name.as_str(),
            "B" | "I" | "BR" | "BI" | "IB" | "IR" | "RB" | "RI" | "SM" | "SB"
        ) || (self.mdoc && is_callable_mdoc(&name));
        let capture = self.pending_tp == 1 && inline_macro;
        if self.pending_tp == 1 && !inline_macro {
            self.pending_tp = 0;
        }
        let mark = self.body.len();

        if self.mdoc && self.mdoc_control(&name, &rest, &args) {
            // handled
        } else {
            self.man_control(&name, &rest, &args);
        }

        if capture {
            let mark = mark.min(self.body.len());
            let mut t = self.body.split_off(mark);
            while t.last().is_some_and(|s| s.text.trim().is_empty()) {
                t.pop();
            }
            self.tag = Some(t);
            self.pending_tp = 2;
        }
    }

    fn man_control(&mut self, name: &str, rest: &str, args: &[String]) {
        match name {
            "TH" => {
                let g = |i: usize| args.get(i).cloned().unwrap_or_default();
                self.title = Some(Title {
                    name: g(0),
                    sec: g(1),
                    date: g(2),
                    source: g(3),
                    manual: g(4),
                });
            }
            "SH" | "SS" => {
                let level = if name == "SH" { 1 } else { 2 };
                if args.is_empty() {
                    self.flush();
                    self.pending_heading = Some(level);
                } else {
                    let t = self.plain_text(&args.join(" "));
                    self.heading(level, t.trim());
                }
            }
            "PP" | "P" | "LP" | "HP" => {
                self.flush();
                self.gap();
                self.hang_active = 0;
            }
            "TP" | "TQ" => {
                self.flush();
                if name == "TP" {
                    self.gap();
                }
                self.hang_active =
                    args.first()
                        .and_then(|a| parse_len(a))
                        .unwrap_or(if self.hang_active > 0 {
                            self.hang_active
                        } else {
                            6
                        });
                self.pending_tp = 1;
            }
            "IP" => {
                self.flush();
                self.gap();
                let tag = match args.first() {
                    Some(t) => self.unescape(t, Font::R),
                    None => Vec::new(),
                };
                self.hang_active = args.get(1).and_then(|a| parse_len(a)).unwrap_or(6);
                self.tag = Some(tag);
                self.pending_tp = 2;
            }
            "RS" => {
                self.flush();
                let add = if self.hang_active > 0 {
                    self.hang_active
                } else {
                    4
                };
                self.rs.push(add);
                self.hang_active = 0;
            }
            "RE" => {
                self.flush();
                self.rs.pop();
                self.hang_active = 0;
            }
            "B" | "I" | "SM" | "SB" => {
                let f = match name {
                    "B" | "SB" => Font::B,
                    "I" => Font::I,
                    _ => Font::R,
                };
                if args.is_empty() {
                    self.pending_font = Some(f);
                } else {
                    self.font_text(args, f);
                }
            }
            "BR" => self.alt(args, [Font::B, Font::R]),
            "BI" => self.alt(args, [Font::B, Font::I]),
            "IB" => self.alt(args, [Font::I, Font::B]),
            "IR" => self.alt(args, [Font::I, Font::R]),
            "RB" => self.alt(args, [Font::R, Font::B]),
            "RI" => self.alt(args, [Font::R, Font::I]),
            "nf" | "EX" | "Vb" => {
                self.flush();
                self.nofill = true;
                self.code_mode = name != "nf";
            }
            "fi" | "EE" | "Ve" => {
                self.flush();
                self.nofill = false;
                self.code_mode = false;
            }
            "br" => self.body.push(Span::plain("\n")),
            "sp" | "Sp" => {
                if self.nofill {
                    self.body.push(Span::plain("\n"));
                } else {
                    self.flush();
                    self.gap();
                }
            }
            "ft" => {
                self.pending_font = match args.first().map(|s| s.as_str()) {
                    Some("B") | Some("3") => Some(Font::B),
                    Some("I") | Some("2") => Some(Font::I),
                    Some("CW") | Some("C") | Some("CR") => Some(Font::C),
                    _ => None,
                };
            }
            "SY" => {
                self.flush();
                self.gap();
                let t = args.first().cloned().unwrap_or_default();
                let sp = self.unescape(&t, Font::B);
                let w = spans_width(&sp) + 1;
                self.hang_active = w.min(20);
                self.tag = Some(sp);
                self.pending_tp = 2;
            }
            "OP" => {
                let mut sp = vec![Span::new("[", self.th.text)];
                if let Some(k) = args.first() {
                    sp.extend(self.unescape(k, Font::B));
                }
                if let Some(v) = args.get(1) {
                    sp.push(Span::plain(" "));
                    sp.extend(self.unescape(v, Font::I));
                }
                sp.push(Span::new("]", self.th.text));
                self.append(sp);
            }
            "YS" => {
                self.flush();
                self.hang_active = 0;
            }
            "UR" | "MT" => {
                let u = args.first().cloned().unwrap_or_default();
                let u = if name == "MT" {
                    format!("mailto:{u}")
                } else {
                    u
                };
                self.link = Some((u, self.body.len()));
            }
            "UE" | "ME" => {
                if let Some((url, idx)) = self.link.take() {
                    let idx = idx.min(self.body.len());
                    let text: String = self.body[idx..].iter().map(|s| s.text.as_str()).collect();
                    let th = self.th;
                    for s in self.body[idx..].iter_mut() {
                        s.style = s.style.merge(th.link);
                    }
                    let t = text.trim();
                    let shown = url.trim_start_matches("mailto:");
                    if t != shown && !url.is_empty() {
                        self.body.push(Span::new(format!(" <{shown}>"), th.url));
                    }
                    if let Some(p) = args.first() {
                        self.body.push(Span::plain(p.clone()));
                    }
                    self.body.push(Span::plain(" "));
                }
            }
            "TS" => {
                self.flush();
                self.gap();
                while let Some(l) = self.q.pop_front() {
                    if l.trim_end().ends_with('.') {
                        break;
                    }
                }
                self.nofill = true;
                self.in_tbl = true;
            }
            "TE" => {
                self.flush();
                self.nofill = false;
                self.in_tbl = false;
            }
            "de" | "de1" | "am" | "am1" | "ig" => {
                while let Some(l) = self.q.pop_front() {
                    if l.trim() == ".." {
                        break;
                    }
                }
            }
            "ds" | "ds1" => {
                let (k, v) = match rest.find(char::is_whitespace) {
                    Some(i) => (&rest[..i], rest[i..].trim_start()),
                    None => (rest, ""),
                };
                let v = v.strip_prefix('"').unwrap_or(v);
                let v = self.plain_text(v);
                self.strings.insert(k.to_string(), v);
            }
            "if" => self.cond(rest, None, false),
            "ie" => self.cond(rest, None, true),
            "el" => {
                let popped = self.ie.pop().unwrap_or(false);
                self.cond(rest, Some(!popped), false);
            }
            _ => {}
        }
    }

    // ---------- mdoc(7) subset ----------

    #[allow(unused_assignments)]
    fn mdoc_inline(&mut self, args: &[String], base: Style) -> Vec<Span> {
        let th = self.th;
        let bold = th.bold;
        let ital = th.italic;
        let code = th.code;
        let mut out: Vec<Span> = Vec::new();
        let mut need_space = false;
        let mut no_space = true;
        let mut cur = base;
        let mut fl = false;
        let mut closers: Vec<&'static str> = Vec::new();

        macro_rules! put {
            ($t:expr, $st:expr) => {{
                if need_space && !no_space {
                    out.push(Span::plain(" "));
                }
                out.push(Span::new($t, $st));
                need_space = true;
                no_space = false;
            }};
        }
        macro_rules! attach {
            ($t:expr, $st:expr) => {{
                out.push(Span::new($t, $st));
                need_space = true;
                no_space = false;
            }};
        }
        macro_rules! open {
            ($t:expr, $st:expr) => {{
                if need_space && !no_space {
                    out.push(Span::plain(" "));
                }
                out.push(Span::new($t, $st));
                need_space = true;
                no_space = true;
            }};
        }

        let mut i = 0;
        while i < args.len() {
            let a = args[i].as_str();
            let next_is_word = |j: usize| {
                j < args.len() && !is_callable_mdoc(&args[j]) && !is_closing_punct(&args[j])
            };
            match a {
                "Fl" => {
                    cur = bold;
                    i += 1;
                    if next_is_word(i) {
                        fl = true;
                    } else {
                        put!("-", cur);
                    }
                    continue;
                }
                "Cm" | "Ic" | "Sy" => cur = bold,
                "Ar" | "Fa" | "Pa" | "Sx" | "Ad" | "Em" => {
                    cur = ital;
                    if !next_is_word(i + 1) && a == "Ar" {
                        put!("file", cur);
                        put!("...", cur);
                    }
                }
                "Va" | "Ev" | "Dv" | "Li" | "Ql" | "Er" | "Ms" | "Cd" | "Fn" | "Ft" => cur = code,
                "No" | "Tn" | "An" => cur = base,
                "Ns" => no_space = true,
                "Ap" => {
                    attach!("'", th.text);
                    no_space = true;
                }
                "Op" => {
                    open!("[", th.text);
                    closers.push("]");
                    cur = base;
                }
                "Oo" => {
                    open!("[", th.text);
                    cur = base;
                }
                "Oc" => attach!("]", th.text),
                "Dq" => {
                    open!("“", th.text);
                    closers.push("”");
                    cur = base;
                }
                "Sq" => {
                    open!("‘", th.text);
                    closers.push("’");
                    cur = base;
                }
                "Pq" => {
                    open!("(", th.text);
                    closers.push(")");
                    cur = base;
                }
                "Qq" => {
                    open!("\"", th.text);
                    closers.push("\"");
                    cur = base;
                }
                "Bq" => {
                    open!("[", th.text);
                    closers.push("]");
                    cur = base;
                }
                "Aq" => {
                    open!("<", th.text);
                    closers.push(">");
                    cur = base;
                }
                "Brq" => {
                    open!("{", th.text);
                    closers.push("}");
                    cur = base;
                }
                "Xr" => {
                    if i + 1 < args.len() {
                        let n = &args[i + 1];
                        let t = match args.get(i + 2) {
                            Some(sec) if !is_closing_punct(sec) => {
                                i += 1;
                                format!("{n}({sec})")
                            }
                            _ => n.clone(),
                        };
                        put!(t, bold);
                        i += 1;
                    }
                }
                "Pf" => {
                    if i + 1 < args.len() {
                        put!(args[i + 1].clone(), cur);
                        no_space = true;
                        i += 1;
                    }
                }
                "Ta" => {
                    out.push(Span::plain("   "));
                    need_space = false;
                }
                "Ux" => put!("UNIX", th.text),
                "Bx" => put!("BSD", th.text),
                "Nx" => put!("NetBSD", th.text),
                "Fx" => put!("FreeBSD", th.text),
                "Ox" => put!("OpenBSD", th.text),
                "Dx" => put!("DragonFly", th.text),
                "At" => put!("AT&T UNIX", th.text),
                "In" => {
                    if i + 1 < args.len() {
                        put!(format!("#include <{}>", args[i + 1]), th.code);
                        i += 1;
                    }
                }
                "Lk" => {
                    if i + 1 < args.len() {
                        let url = args[i + 1].clone();
                        if let Some(t) = args.get(i + 2).filter(|t| !is_closing_punct(t)) {
                            put!(t.clone(), th.link);
                            put!(format!("({url})"), th.url);
                            i += 1;
                        } else {
                            put!(url, th.link);
                        }
                        i += 1;
                    }
                }
                "Mt" => {
                    if i + 1 < args.len() {
                        put!(args[i + 1].clone(), th.link);
                        i += 1;
                    }
                }
                "Nm" => {
                    cur = bold;
                    if next_is_word(i + 1) {
                        if self.nm.is_empty() {
                            self.nm = args[i + 1].clone();
                        }
                    } else {
                        let n = if self.nm.is_empty() {
                            "?".to_string()
                        } else {
                            self.nm.clone()
                        };
                        put!(n, bold);
                    }
                }
                p if is_closing_punct(p) => {
                    attach!(p.to_string(), th.text);
                    cur = base;
                }
                "(" | "[" => open!(a.to_string(), th.text),
                w => {
                    let w = self.plain_text(w);
                    let t = if fl {
                        fl = false;
                        format!("-{w}")
                    } else {
                        w
                    };
                    put!(t, cur);
                }
            }
            i += 1;
        }
        for c in closers.into_iter().rev() {
            attach!(c, th.text);
        }
        out
    }

    fn mdoc_control(&mut self, name: &str, _rest: &str, args: &[String]) -> bool {
        let th = self.th;
        match name {
            "Dd" => {
                if let Some(t) = self.title.as_mut() {
                    t.date = args.join(" ");
                } else {
                    self.title = Some(Title {
                        date: args.join(" "),
                        ..Title::default()
                    });
                }
            }
            "Dt" => {
                let t = self.title.get_or_insert_with(Title::default);
                t.name = args.first().cloned().unwrap_or_default();
                t.sec = args.get(1).cloned().unwrap_or_default();
            }
            "Os" => {
                let t = self.title.get_or_insert_with(Title::default);
                t.source = args.join(" ");
            }
            "Sh" | "Ss" => {
                let level = if name == "Sh" { 1 } else { 2 };
                let t = args.join(" ");
                self.heading(level, &t);
            }
            "Pp" => {
                self.flush();
                self.gap();
                if let Some(l) = self.lists.last() {
                    self.hang_active = l.hang;
                } else {
                    self.hang_active = 0;
                }
            }
            "Nd" => {
                let sp = self.mdoc_inline(args, th.text);
                self.body.push(Span::new("— ", th.text));
                self.append(sp);
            }
            "Nm" => {
                if self.section == "SYNOPSIS" && !self.body.iter().all(|s| s.text.trim().is_empty())
                {
                    self.body.push(Span::plain("\n"));
                }
                let mut a = vec!["Nm".to_string()];
                a.extend(args.iter().cloned());
                let sp = self.mdoc_inline(&a, th.text);
                self.append(sp);
            }
            "Bl" => {
                self.flush();
                self.gap();
                let mut kind = "item".to_string();
                let mut hang = 6usize;
                let mut it = args.iter().peekable();
                while let Some(a) = it.next() {
                    match a.as_str() {
                        "-tag" | "-bullet" | "-dash" | "-hyphen" | "-enum" | "-item" | "-inset"
                        | "-ohang" | "-hang" | "-column" => kind = a[1..].to_string(),
                        "-width" => {
                            if let Some(w) = it.next() {
                                hang = parse_len(w)
                                    .unwrap_or_else(|| w.chars().count())
                                    .clamp(2, 16)
                                    + 1;
                            }
                        }
                        _ => {}
                    }
                }
                if matches!(kind.as_str(), "bullet" | "dash" | "hyphen") {
                    hang = 2;
                }
                if kind == "enum" {
                    hang = 4;
                }
                self.lists.push(MList {
                    kind,
                    hang,
                    count: 0,
                });
            }
            "It" => {
                self.flush();
                let Some(list) = self.lists.last().cloned() else {
                    self.gap();
                    return true;
                };
                if !matches!(list.kind.as_str(), "column") {
                    self.gap();
                }
                self.hang_active = 0;
                match list.kind.as_str() {
                    "tag" | "hang" | "ohang" => {
                        let tag = self.mdoc_inline(args, th.bold);
                        self.hang_active = list.hang;
                        self.tag = Some(tag);
                        self.pending_tp = 2;
                    }
                    "bullet" | "dash" | "hyphen" => {
                        let m = if list.kind == "bullet" { "•" } else { "–" };
                        self.hang_active = 2;
                        self.tag = Some(vec![Span::new(m, th.bullet)]);
                        self.pending_tp = 2;
                    }
                    "enum" => {
                        if let Some(l) = self.lists.last_mut() {
                            l.count += 1;
                        }
                        let n = self.lists.last().map_or(1, |l| l.count);
                        self.hang_active = 4;
                        self.tag = Some(vec![Span::new(format!("{n}."), th.bullet)]);
                        self.pending_tp = 2;
                    }
                    "column" => {
                        let sp = self.mdoc_inline(args, th.text);
                        self.append(sp);
                    }
                    _ => {
                        if !args.is_empty() {
                            let sp = self.mdoc_inline(args, th.bold);
                            self.append(sp);
                        }
                    }
                }
            }
            "El" => {
                self.flush();
                self.lists.pop();
                self.hang_active = self.lists.last().map_or(0, |l| l.hang);
                self.gap();
            }
            "Bd" => {
                self.flush();
                self.gap();
                if args.iter().any(|a| a == "-literal" || a == "-unfilled") {
                    self.nofill = true;
                    self.code_mode = true;
                }
            }
            "Ed" => {
                self.flush();
                self.nofill = false;
                self.code_mode = false;
            }
            "Dl" | "D1" => {
                self.flush();
                let sp = self.mdoc_inline(args, th.code);
                let ind = BASE + self.rs_total() + self.hang_active + 4;
                let mut row = vec![spaces(ind)];
                row.extend(sp);
                self.push_line(row);
            }
            "Sm" | "Bk" | "Ek" | "Rs" | "Re" | "Lb" | "Ex" | "Rv" | "Tg" | "Sh2" => {}
            n if n.starts_with('%') => {}
            n if is_callable_mdoc(n) => {
                let mut a = vec![n.to_string()];
                a.extend(args.iter().cloned());
                let sp = self.mdoc_inline(&a, th.text);
                self.append(sp);
            }
            _ => return false,
        }
        true
    }

    fn run(&mut self) {
        while let Some(line) = self.q.pop_front() {
            let is_ctl = line.starts_with('.')
                || (line.starts_with('\'')
                    && line[1..].starts_with(|c: char| {
                        c.is_alphabetic() || c == '\\' || c.is_whitespace()
                    }));
            if is_ctl {
                self.control(&line);
            } else {
                self.text(&line);
            }
        }
        self.flush();
    }

    fn finish(mut self) -> Vec<Line> {
        let th = self.th;
        while self.out.last().is_some_and(|l| l.is_empty()) {
            self.out.pop();
        }
        let width = self.width;
        let mut res: Vec<Line> = Vec::new();
        let title = self.title.clone().filter(|t| !t.name.is_empty());
        let three = |l: &str, c: &str, r: &str| -> Line {
            let (lw, cw, rw) = (text_width(l), text_width(c), text_width(r));
            let total = lw + cw + rw;
            let text = if total + 4 <= width {
                let gap = width - total;
                let left_gap = gap / 2;
                let right_gap = gap - left_gap;
                format!("{l}{}{c}{}{r}", " ".repeat(left_gap), " ".repeat(right_gap))
            } else {
                format!("{l}  {c}  {r}")
            };
            vec![Span::new(text, th.dim)]
        };
        if let Some(t) = &title {
            let nm = if t.sec.is_empty() {
                t.name.clone()
            } else {
                format!("{}({})", t.name, t.sec)
            };
            res.push(three(&nm, &t.manual, &nm));
            res.push(Vec::new());
        }
        res.extend(self.out);
        if let Some(t) = &title {
            let nm = if t.sec.is_empty() {
                t.name.clone()
            } else {
                format!("{}({})", t.name, t.sec)
            };
            res.push(Vec::new());
            res.push(three(&t.source, &t.date, &nm));
        }
        res
    }
}

fn base_regular(base: Font) -> Font {
    if base == Font::C {
        Font::C
    } else {
        Font::R
    }
}

/// True if `src` looks like roff man/mdoc source.
pub fn looks_like_roff(src: &str) -> bool {
    src.lines().take(40).any(|l| {
        let l = l.trim_start();
        l.starts_with(".TH ")
            || l.starts_with(".Dd")
            || l.starts_with(".Dt ")
            || l.starts_with(".SH ")
            || l.starts_with(".\\\"")
            || l.starts_with(".so ")
    })
}

pub fn render(src: &str, th: &Theme, width: usize) -> Vec<Line> {
    // join continuation lines (odd number of trailing backslashes)
    let mut lines: VecDeque<String> = VecDeque::new();
    let mut carry: Option<String> = None;
    for raw in src.replace("\r\n", "\n").lines() {
        let mut cur = match carry.take() {
            Some(mut c) => {
                c.push_str(raw);
                c
            }
            None => raw.to_string(),
        };
        let trailing = cur.chars().rev().take_while(|c| *c == '\\').count();
        if trailing % 2 == 1 {
            cur.pop();
            carry = Some(cur);
        } else {
            lines.push_back(cur);
        }
    }
    if let Some(c) = carry {
        lines.push_back(c);
    }
    let mdoc = lines
        .iter()
        .any(|l| l.starts_with(".Dd") || l.starts_with(".Dt "));
    let mut r = R {
        th,
        width: width.max(30),
        out: Vec::new(),
        q: lines,
        strings: HashMap::new(),
        title: None,
        body: Vec::new(),
        tag: None,
        hang_active: 0,
        rs: Vec::new(),
        nofill: false,
        code_mode: false,
        pending_font: None,
        pending_tp: 0,
        pending_heading: None,
        ie: Vec::new(),
        join_next: false,
        last_blank: true,
        link: None,
        mdoc,
        section: String::new(),
        nm: String::new(),
        lists: Vec::new(),
        in_tbl: false,
    };
    r.run();
    r.finish()
}

/// First `NAME` line description for listings, e.g. "foo - does things".
pub fn name_line(src: &str) -> Option<String> {
    let mut lines = src.lines();
    while let Some(l) = lines.next() {
        let t = l.trim();
        let is_name = (t.starts_with(".SH") && t.to_ascii_uppercase().contains("NAME"))
            || t.starts_with(".Sh NAME");
        if !is_name {
            continue;
        }
        let mut nm = String::new();
        for n in lines.by_ref() {
            let n = n.trim();
            if n.is_empty() || n.starts_with(".\\\"") {
                continue;
            }
            if n.starts_with(".Sh") || n.starts_with(".SH") {
                break;
            }
            if let Some(d) = n.strip_prefix(".Nd") {
                let d = d.trim().to_string();
                return Some(if nm.is_empty() {
                    d
                } else {
                    format!("{nm} - {d}")
                });
            }
            if let Some(x) = n.strip_prefix(".Nm") {
                if nm.is_empty() {
                    nm = x.trim().to_string();
                }
                continue;
            }
            if n.starts_with('.') {
                continue;
            }
            let n = n
                .replace("\\-", "-")
                .replace("\\fB", "")
                .replace("\\fR", "")
                .replace("\\fI", "")
                .replace("\\fP", "")
                .replace("\\&", "");
            let n = n.trim().to_string();
            if !n.is_empty() {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{line_text, theme};

    fn r(src: &str, w: usize) -> String {
        let th = theme::by_name("fruity").unwrap();
        render(src, &th, w)
            .iter()
            .map(|l| line_text(l))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn basic_man_page() {
        let src = r#".\" comment
.TH FOO 1 "Jan 2026" "foo 1.0" "Foo Manual"
.SH NAME
foo \- do \fBfoo\fR things
.SH SYNOPSIS
.B foo
[\fB\-v\fR] \fIfile\fR
.SH OPTIONS
.TP
.BR \-v ", " \-\-verbose
Be loud.
.TP
.B \-\-a-very-long-option\-name
Description goes
on a second line.
.PP
Plain paragraph with \(em dash.
.nf
  code  line
.fi
"#;
        let t = r(src, 70);
        assert!(t.contains("FOO(1)"), "{t}");
        assert!(t.contains("NAME\n    foo - do foo things"), "{t}");
        assert!(t.contains("foo [-v] file"), "{t}");
        assert!(t.contains("    -v, --verbose\n          Be loud."), "{t}");
        assert!(
            t.contains(
                "    --a-very-long-option-name\n          Description goes on a second line."
            ),
            "{t}"
        );
        assert!(t.contains("Plain paragraph with — dash."), "{t}");
        assert!(t.contains("      code  line"), "{t}");
    }

    #[test]
    fn conditionals_and_strings() {
        let src = ".ds Aq '\n.ie n \\{\\\n.  ds C` \"\n.\\}\n.el \\{\\\n.  ds C` `\n.\\}\n.if t .ds X no\n.SH T\nq:\\*(Aq x \\*[X].\n";
        let t = r(src, 60);
        assert!(t.contains("q:' x ."), "{t}");
    }

    #[test]
    fn macro_def_skipped() {
        let t = r(".de Foo\n.SH BAD\n..\n.SH GOOD\nhi\n", 60);
        assert!(t.contains("GOOD") && !t.contains("BAD"), "{t}");
    }

    #[test]
    fn mdoc_basic() {
        let src = ".Dd January 1, 2026\n.Dt TOOL 1\n.Os\n.Sh NAME\n.Nm tool\n.Nd do things\n.Sh SYNOPSIS\n.Nm\n.Op Fl abc\n.Op Fl f Ar file\n.Sh DESCRIPTION\nThe\n.Nm\nutility.\n.Bl -tag -width Ds\n.It Fl a\nAll.\n.It Fl f Ar file\nFrom file.\n.El\nSee\n.Xr man 1 .\n";
        let t = r(src, 70);
        assert!(t.contains("tool — do things"), "{t}");
        assert!(t.contains("tool [-abc] [-f file]"), "{t}");
        assert!(t.contains("The tool utility."), "{t}");
        assert!(t.contains("-a"), "{t}");
        assert!(t.contains("-f file"), "{t}");
        assert!(t.contains("See man(1)."), "{t}");
    }

    #[test]
    fn detect() {
        assert!(looks_like_roff(".TH X 1\n"));
        assert!(!looks_like_roff("# hi\n"));
    }
}
