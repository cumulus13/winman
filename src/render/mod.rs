//! Rendering core: styled spans/lines, ANSI output, and the per-format renderers.

use unicode_width::UnicodeWidthStr;

pub mod blocks;
pub mod highlight;
pub mod html;
pub mod markdown;
pub mod plain;
pub mod roff;
pub mod theme;
pub mod wrap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

impl Style {
    pub fn color(c: Rgb) -> Self {
        Style {
            fg: Some(c),
            ..Style::default()
        }
    }
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    pub fn on(mut self, bg: Rgb) -> Self {
        self.bg = Some(bg);
        self
    }
    /// Overlay `o` on top of `self`: colours from `o` win, attributes accumulate.
    pub fn merge(self, o: Style) -> Style {
        Style {
            fg: o.fg.or(self.fg),
            bg: o.bg.or(self.bg),
            bold: self.bold || o.bold,
            italic: self.italic || o.italic,
            underline: self.underline || o.underline,
            reverse: self.reverse || o.reverse,
        }
    }
    pub fn is_plain(&self) -> bool {
        *self == Style::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

impl Span {
    pub fn new(text: impl Into<String>, style: Style) -> Self {
        Span {
            text: text.into(),
            style,
        }
    }
    pub fn plain(text: impl Into<String>) -> Self {
        Span {
            text: text.into(),
            style: Style::default(),
        }
    }
}

pub type Line = Vec<Span>;

pub fn text_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

pub fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| text_width(&s.text)).sum()
}

#[cfg(test)]
pub fn line_text(line: &[Span]) -> String {
    line.iter().map(|s| s.text.as_str()).collect()
}

pub fn spaces(n: usize) -> Span {
    Span::plain(" ".repeat(n))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    None,
    Ansi256,
    TrueColor,
}

pub fn to_ansi(lines: &[Line], mode: ColorMode) -> String {
    let mut out = String::new();
    for line in lines {
        let mut cur: Option<(Style, String)> = None;
        let emit = |out: &mut String, st: Style, text: &str| {
            if mode == ColorMode::None {
                if st.reverse {
                    out.push_str("\x1b[7m");
                    out.push_str(text);
                    out.push_str("\x1b[0m");
                } else {
                    out.push_str(text);
                }
            } else if st.is_plain() {
                out.push_str(text);
            } else {
                out.push_str(&sgr(&st, mode));
                out.push_str(text);
                out.push_str("\x1b[0m");
            }
        };
        for s in line {
            match cur.as_mut() {
                Some((st, buf)) if *st == s.style => buf.push_str(&s.text),
                _ => {
                    if let Some((st, buf)) = cur.take() {
                        emit(&mut out, st, &buf);
                    }
                    cur = Some((s.style, s.text.clone()));
                }
            }
        }
        if let Some((st, buf)) = cur.take() {
            emit(&mut out, st, &buf);
        }
        out.push('\n');
    }
    out
}

fn sgr(st: &Style, mode: ColorMode) -> String {
    let mut p: Vec<String> = Vec::new();
    if st.bold {
        p.push("1".into());
    }
    if st.italic {
        p.push("3".into());
    }
    if st.underline {
        p.push("4".into());
    }
    if st.reverse {
        p.push("7".into());
    }
    if let Some(c) = st.fg {
        p.push(color_code(38, c, mode));
    }
    if let Some(c) = st.bg {
        p.push(color_code(48, c, mode));
    }
    format!("\x1b[{}m", p.join(";"))
}

fn color_code(base: u8, c: Rgb, mode: ColorMode) -> String {
    match mode {
        ColorMode::Ansi256 => format!("{};5;{}", base, to_256(c)),
        _ => format!("{};2;{};{};{}", base, c.0, c.1, c.2),
    }
}

fn to_256(c: Rgb) -> u8 {
    let (r, g, b) = (c.0 as i32, c.1 as i32, c.2 as i32);
    if r == g && g == b {
        return if r < 8 {
            16
        } else if r > 248 {
            231
        } else {
            (232.0 + ((r - 8) as f32 / 247.0 * 23.0).round()) as u8
        };
    }
    let q = |v: i32| ((v as f32) / 255.0 * 5.0).round() as i32;
    (16 + 36 * q(r) + 6 * q(g) + q(b)) as u8
}

/// Remove ANSI escape sequences (CSI/OSC) from text.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            match it.peek() {
                Some('[') => {
                    it.next();
                    for n in it.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    it.next();
                    while let Some(n) = it.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' {
                            it.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_strip() {
        assert_eq!(strip_ansi("\x1b[1;31mred\x1b[0m ok"), "red ok");
    }

    #[test]
    fn plain_has_no_escapes() {
        let l = vec![Span::new("x", Style::color(Rgb(1, 2, 3)).bold())];
        assert_eq!(to_ansi(std::slice::from_ref(&l), ColorMode::None), "x\n");
        assert!(to_ansi(&[l], ColorMode::TrueColor).contains("38;2;1;2;3"));
    }
}
