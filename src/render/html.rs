//! A small HTML → terminal renderer (also used to clean inline HTML inside Markdown).

use super::blocks::{Emit, SegKind};
use super::highlight::highlight;
use super::theme::Theme;
use super::{spaces, Line, Span, Style};

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(j) = rest[..rest.len().min(12)].find(';') {
            let ent = &rest[1..j];
            let rep: Option<String> = match ent {
                "amp" => Some("&".into()),
                "lt" => Some("<".into()),
                "gt" => Some(">".into()),
                "quot" => Some("\"".into()),
                "apos" | "#39" => Some("'".into()),
                "nbsp" => Some(" ".into()),
                "copy" => Some("©".into()),
                "reg" => Some("®".into()),
                "mdash" => Some("—".into()),
                "ndash" => Some("–".into()),
                "hellip" => Some("…".into()),
                "laquo" => Some("«".into()),
                "raquo" => Some("»".into()),
                "larr" => Some("←".into()),
                "rarr" => Some("→".into()),
                _ => {
                    if let Some(h) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                        u32::from_str_radix(h, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    } else if let Some(d) = ent.strip_prefix('#') {
                        d.parse::<u32>()
                            .ok()
                            .and_then(char::from_u32)
                            .map(|c| c.to_string())
                    } else {
                        None
                    }
                }
            };
            if let Some(r) = rep {
                out.push_str(&r);
                rest = &rest[j + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

#[derive(Debug)]
pub(crate) enum Tok {
    Text(String),
    Open {
        name: String,
        attrs: String,
        self_close: bool,
    },
    Close(String),
}

pub(crate) fn lex(src: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let b = src.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    while i < b.len() {
        if b[i] == b'<' {
            // comment
            if src[i..].starts_with("<!--") {
                if i > text_start {
                    toks.push(Tok::Text(src[text_start..i].to_string()));
                }
                i = src[i..].find("-->").map(|k| i + k + 3).unwrap_or(b.len());
                text_start = i;
                continue;
            }
            let next = b.get(i + 1).copied().unwrap_or(b' ');
            if next.is_ascii_alphabetic() || next == b'/' || next == b'!' || next == b'?' {
                if let Some(end) = find_tag_end(src, i) {
                    if i > text_start {
                        toks.push(Tok::Text(src[text_start..i].to_string()));
                    }
                    let inner = &src[i + 1..end];
                    i = end + 1;
                    text_start = i;
                    if inner.starts_with('!') || inner.starts_with('?') {
                        continue;
                    }
                    if let Some(name) = inner.strip_prefix('/') {
                        toks.push(Tok::Close(name.trim().to_ascii_lowercase()));
                        continue;
                    }
                    let self_close = inner.ends_with('/');
                    let inner = inner.trim_end_matches('/');
                    let (name, attrs) = match inner.find(|c: char| c.is_whitespace()) {
                        Some(k) => (&inner[..k], &inner[k..]),
                        None => (inner, ""),
                    };
                    let name = name.to_ascii_lowercase();
                    // raw-text elements: skip their content entirely
                    if (name == "script" || name == "style") && !self_close {
                        let close = format!("</{}", name);
                        let lower = src[i..].to_ascii_lowercase();
                        let skip = lower.find(&close).map(|k| i + k).unwrap_or(b.len());
                        let after = src[skip..]
                            .find('>')
                            .map(|k| skip + k + 1)
                            .unwrap_or(b.len());
                        i = after;
                        text_start = i;
                        continue;
                    }
                    toks.push(Tok::Open {
                        name,
                        attrs: attrs.to_string(),
                        self_close,
                    });
                    continue;
                }
            }
        }
        i += 1;
    }
    if text_start < b.len() {
        toks.push(Tok::Text(src[text_start..].to_string()));
    }
    toks
}

fn find_tag_end(src: &str, start: usize) -> Option<usize> {
    let b = src.as_bytes();
    let mut q: Option<u8> = None;
    for (k, &c) in b.iter().enumerate().skip(start + 1) {
        match q {
            Some(qc) => {
                if c == qc {
                    q = None;
                }
            }
            None => {
                if c == b'"' || c == b'\'' {
                    q = Some(c);
                } else if c == b'>' {
                    return Some(k);
                }
            }
        }
    }
    None
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(k) = lower[from..].find(name) {
        let s = from + k;
        let before_ok = s == 0 || !lower.as_bytes()[s - 1].is_ascii_alphanumeric();
        let after = &attrs[s + name.len()..];
        let after_trim = after.trim_start();
        if before_ok && after_trim.starts_with('=') {
            let v = after_trim[1..].trim_start();
            let val = if let Some(r) = v.strip_prefix('"') {
                r.split('"').next().unwrap_or("")
            } else if let Some(r) = v.strip_prefix('\'') {
                r.split('\'').next().unwrap_or("")
            } else {
                v.split(|c: char| c.is_whitespace()).next().unwrap_or("")
            };
            return Some(decode_entities(val));
        }
        from = s + name.len();
    }
    None
}

/// Escape text for an HTML text node or a double-quoted attribute value.
#[cfg(feature = "web")]
pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// All `name="value"` pairs of a tag's attribute string (names lower-cased, values entity-decoded).
#[cfg(feature = "web")]
pub(crate) fn parse_attrs(attrs: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let c: Vec<char> = attrs.chars().collect();
    let mut i = 0;
    while i < c.len() {
        while i < c.len() && (c[i].is_whitespace() || c[i] == '/') {
            i += 1;
        }
        let start = i;
        while i < c.len() && !c[i].is_whitespace() && c[i] != '=' && c[i] != '/' {
            i += 1;
        }
        if start == i {
            break;
        }
        let name: String = c[start..i].iter().collect::<String>().to_ascii_lowercase();
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        let mut val = String::new();
        if i < c.len() && c[i] == '=' {
            i += 1;
            while i < c.len() && c[i].is_whitespace() {
                i += 1;
            }
            if i < c.len() && (c[i] == '"' || c[i] == '\'') {
                let q = c[i];
                i += 1;
                while i < c.len() && c[i] != q {
                    val.push(c[i]);
                    i += 1;
                }
                i += 1;
            } else {
                while i < c.len() && !c[i].is_whitespace() {
                    val.push(c[i]);
                    i += 1;
                }
            }
        }
        out.push((name, decode_entities(&val)));
    }
    out
}

/// Strip tags from a snippet; `<br>` becomes a newline.
pub fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    for t in lex(s) {
        match t {
            Tok::Text(t) => out.push_str(&decode_entities(&t)),
            Tok::Open { name, .. } if name == "br" => out.push('\n'),
            _ => {}
        }
    }
    out
}

/// Pull `<title>` text (for listings).
pub fn title_of(src: &str) -> Option<String> {
    let lower = src.to_ascii_lowercase();
    let a = lower.find("<title")?;
    let a = lower[a..].find('>')? + a + 1;
    let b = lower[a..].find("</title")? + a;
    let t = decode_entities(src[a..b].trim());
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

struct H<'a> {
    e: Emit<'a>,
    inline: Vec<Span>,
    bold: u32,
    italic: u32,
    code: u32,
    link: Vec<(String, usize)>,
    heading: Option<u8>,
    skip: u32,
    pre: Option<String>,
    lists: Vec<Option<u32>>,
    quote: u32,
}

fn is_block(n: &str) -> bool {
    matches!(
        n,
        "p" | "div"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "table"
            | "tr"
            | "figure"
            | "figcaption"
            | "form"
            | "fieldset"
            | "address"
            | "details"
            | "summary"
            | "hr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "body"
            | "blockquote"
            | "pre"
    )
}

impl<'a> H<'a> {
    fn cur_style(&self) -> Style {
        let th = self.e.th;
        let mut s = match self.heading {
            Some(1) => th.h1,
            Some(2) => th.h2,
            Some(3) => th.h3,
            Some(_) => th.h4,
            None => th.text,
        };
        if self.bold > 0 {
            s = s.merge(th.bold);
        }
        if self.italic > 0 {
            s = s.merge(th.italic);
        }
        if self.code > 0 {
            s = s.merge(th.code);
        }
        if !self.link.is_empty() {
            s = s.merge(th.link);
        }
        s
    }

    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.inline);
        while spans.first().is_some_and(|s| s.text.trim().is_empty()) {
            spans.remove(0);
        }
        while spans.last().is_some_and(|s| s.text.trim().is_empty()) {
            spans.pop();
        }
        if spans.is_empty() {
            return;
        }
        self.e.para(&spans);
    }

    fn block_start(&mut self) {
        self.flush();
        self.e.gap();
    }

    fn text(&mut self, t: &str) {
        if let Some(buf) = self.pre.as_mut() {
            buf.push_str(&decode_entities(t));
            return;
        }
        if self.skip > 0 {
            return;
        }
        let d = decode_entities(t);
        let collapsed = {
            let mut s = String::new();
            let mut ws = false;
            for c in d.chars() {
                if c.is_whitespace() && c != '\u{a0}' {
                    if !ws {
                        s.push(' ');
                    }
                    ws = true;
                } else {
                    s.push(c);
                    ws = false;
                }
            }
            s
        };
        if collapsed.trim().is_empty() && self.inline.is_empty() {
            return;
        }
        let st = self.cur_style();
        self.inline.push(Span::new(collapsed, st));
    }

    fn open(&mut self, name: &str, attrs: &str) {
        let th = self.e.th;
        match name {
            "head" | "title" | "template" | "noscript" => self.skip += 1,
            "br" => self.inline.push(Span::plain("\n")),
            "hr" => {
                self.block_start();
                self.e.gap();
                self.e.rule();
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.block_start();
                self.heading = Some(name.as_bytes()[1] - b'0');
            }
            "pre" => {
                self.block_start();
                self.pre = Some(String::new());
            }
            "blockquote" => {
                self.block_start();
                self.quote += 1;
                self.e.push_seg(
                    SegKind::Quote,
                    vec![Span::new("│ ", th.quote)],
                    vec![Span::new("│ ", th.quote)],
                );
            }
            "ul" | "ol" => {
                self.flush();
                if self.lists.is_empty() {
                    self.e.gap();
                }
                self.lists.push(if name == "ol" { Some(1) } else { None });
            }
            "li" => {
                self.flush();
                let (marker, w) = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        let m = format!("{}. ", n);
                        *n += 1;
                        let w = m.chars().count();
                        (m, w)
                    }
                    _ => ("• ".to_string(), 2),
                };
                self.e.push_seg(
                    SegKind::Item,
                    vec![Span::new(marker, th.bullet)],
                    vec![spaces(w)],
                );
            }
            "dt" => {
                self.block_start();
                self.bold += 1;
            }
            "dd" => {
                self.flush();
                self.e
                    .push_seg(SegKind::Item, vec![spaces(4)], vec![spaces(4)]);
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav"
            | "aside" | "dl" | "table" | "tr" | "figure" | "figcaption" | "form" | "fieldset"
            | "address" | "details" | "summary" | "body" => {
                self.block_start();
            }
            "td" | "th" => {
                if !self.inline.is_empty() {
                    self.inline.push(Span::new("  │  ", th.dim));
                }
                if name == "th" {
                    self.bold += 1;
                }
            }
            "b" | "strong" => self.bold += 1,
            "i" | "em" | "cite" | "var" | "dfn" => self.italic += 1,
            "code" | "tt" | "kbd" | "samp" => self.code += 1,
            "a" => {
                let href = attr(attrs, "href").unwrap_or_default();
                self.link.push((href, self.inline.len()));
            }
            "img" => {
                if let Some(alt) = attr(attrs, "alt") {
                    if !alt.trim().is_empty() {
                        self.inline
                            .push(Span::new(format!("[{}]", alt.trim()), th.dim));
                    }
                }
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        let th = self.e.th;
        match name {
            "head" | "title" | "template" | "noscript" => self.skip = self.skip.saturating_sub(1),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.heading = None;
            }
            "pre" => {
                if let Some(buf) = self.pre.take() {
                    let text = buf.trim_matches('\n').to_string();
                    let lines: Vec<Line> = highlight(th, None, &text);
                    self.e.gap();
                    self.e.code(lines);
                }
            }
            "blockquote" => {
                self.flush();
                if self.quote > 0 {
                    self.quote -= 1;
                    self.e.pop_seg();
                }
            }
            "ul" | "ol" => {
                self.flush();
                self.lists.pop();
            }
            "li" | "dd" => {
                self.flush();
                self.e.pop_seg();
            }
            "dt" => {
                self.flush();
                self.bold = self.bold.saturating_sub(1);
            }
            "th" => self.bold = self.bold.saturating_sub(1),
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "nav"
            | "aside" | "dl" | "table" | "tr" | "figure" | "figcaption" | "form" | "fieldset"
            | "address" | "details" | "summary" | "body" => {
                self.flush();
            }
            "b" | "strong" => self.bold = self.bold.saturating_sub(1),
            "i" | "em" | "cite" | "var" | "dfn" => self.italic = self.italic.saturating_sub(1),
            "code" | "tt" | "kbd" | "samp" => self.code = self.code.saturating_sub(1),
            "a" => {
                if let Some((url, idx)) = self.link.pop() {
                    let text: String = self.inline[idx.min(self.inline.len())..]
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect();
                    let t = text.trim();
                    let show = !(url.is_empty()
                        || url.starts_with('#')
                        || t == url
                        || url
                            .trim_start_matches("https://")
                            .trim_start_matches("http://")
                            == t
                        || url.starts_with("javascript:"));
                    if show {
                        self.inline.push(Span::new(format!(" ({})", url), th.url));
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn render(src: &str, th: &Theme, width: usize) -> Vec<Line> {
    let mut h = H {
        e: Emit::new(th, width),
        inline: Vec::new(),
        bold: 0,
        italic: 0,
        code: 0,
        link: Vec::new(),
        heading: None,
        skip: 0,
        pre: None,
        lists: Vec::new(),
        quote: 0,
    };
    for t in lex(src) {
        match t {
            Tok::Text(t) => h.text(&t),
            Tok::Open {
                name,
                attrs,
                self_close,
            } => {
                h.open(&name, &attrs);
                if self_close && !matches!(name.as_str(), "br" | "hr" | "img") {
                    h.close(&name);
                }
                let _ = is_block(&name);
            }
            Tok::Close(n) => {
                if h.pre.is_some() && n != "pre" {
                    continue;
                }
                h.close(&n)
            }
        }
    }
    h.flush();
    h.e.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{line_text, theme};

    #[test]
    fn entities_and_tags() {
        assert_eq!(strip_tags("a <b>b</b> &amp; c<br>d &#65;"), "a b & c\nd A");
    }

    #[test]
    fn renders_structure() {
        let th = theme::by_name("fruity").unwrap();
        let l = render(
            "<html><head><title>T</title><style>p{}</style></head><body><h1>Head</h1><p>Hello <b>big</b> <a href=\"http://x.y\">link</a></p><ul><li>one</li><li>two</li></ul><pre>code  here</pre></body></html>",
            &th,
            60,
        );
        let t: Vec<String> = l.iter().map(|x| line_text(x)).collect();
        let all = t.join("\n");
        assert!(all.contains("Head"));
        assert!(all.contains("Hello big link (http://x.y)"));
        assert!(all.contains("• one"));
        assert!(all.contains("• two"));
        assert!(all.contains("code  here"));
        assert!(!all.contains("p{}"));
    }

    #[test]
    fn title() {
        assert_eq!(
            title_of("<TITLE> My  Doc </TITLE>").as_deref(),
            Some("My Doc")
        );
    }
}
