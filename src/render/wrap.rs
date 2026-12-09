//! Word wrapping over styled spans.

use super::{spans_width, text_width, Line, Span, Style};
use unicode_width::UnicodeWidthChar;

enum Tok {
    Word(Vec<Span>, usize),
    Space,
    Break,
}

fn is_ws(c: char) -> bool {
    c.is_whitespace() && c != '\u{a0}'
}

fn tokenize(spans: &[Span]) -> Vec<Tok> {
    let mut toks: Vec<Tok> = Vec::new();
    let mut word: Vec<Span> = Vec::new();
    let mut ww = 0usize;
    for sp in spans {
        let mut buf = String::new();
        for ch in sp.text.chars() {
            if ch == '\n' || is_ws(ch) {
                if !buf.is_empty() {
                    ww += text_width(&buf);
                    word.push(Span::new(std::mem::take(&mut buf), sp.style));
                }
                if !word.is_empty() {
                    toks.push(Tok::Word(std::mem::take(&mut word), ww));
                    ww = 0;
                }
                if ch == '\n' {
                    toks.push(Tok::Break);
                } else if !matches!(toks.last(), Some(Tok::Space)) {
                    toks.push(Tok::Space);
                }
            } else {
                buf.push(if ch == '\u{a0}' { ' ' } else { ch });
            }
        }
        if !buf.is_empty() {
            ww += text_width(&buf);
            word.push(Span::new(buf, sp.style));
        }
    }
    if !word.is_empty() {
        toks.push(Tok::Word(word, ww));
    }
    toks
}

fn push_char(line: &mut Line, ch: char, style: Style) {
    match line.last_mut() {
        Some(last) if last.style == style => last.text.push(ch),
        _ => line.push(Span::new(ch.to_string(), style)),
    }
}

/// Wrap `spans` to `width` columns. `first`/`rest` are prefixes (indent, bullets, quote bars)
/// for the first and the following lines.
pub fn wrap(spans: &[Span], width: usize, first: &[Span], rest: &[Span]) -> Vec<Line> {
    let width = width.max(10);
    let rw = spans_width(rest);
    let mut lines: Vec<Line> = Vec::new();
    let mut line: Line = first.to_vec();
    let mut w = spans_width(first);
    let mut content = false;
    let mut sp = false;

    for tok in tokenize(spans) {
        match tok {
            Tok::Space => {
                if content {
                    sp = true;
                }
            }
            Tok::Break => {
                lines.push(std::mem::replace(&mut line, rest.to_vec()));
                w = rw;
                content = false;
                sp = false;
            }
            Tok::Word(ws, ww) => {
                let need = ww + usize::from(sp);
                if content && w + need > width {
                    lines.push(std::mem::replace(&mut line, rest.to_vec()));
                    w = rw;
                    content = false;
                    sp = false;
                }
                if !content && w + ww > width {
                    for s in &ws {
                        for ch in s.text.chars() {
                            let cw = ch.width().unwrap_or(0);
                            if content && w + cw > width {
                                lines.push(std::mem::replace(&mut line, rest.to_vec()));
                                w = rw;
                            }
                            push_char(&mut line, ch, s.style);
                            w += cw;
                            content = true;
                        }
                    }
                } else {
                    if sp && content {
                        let st = match (line.last(), ws.first()) {
                            (Some(a), Some(b)) if a.style == b.style && !b.style.underline => {
                                a.style
                            }
                            _ => Style::default(),
                        };
                        line.push(Span::new(" ", st));
                        w += 1;
                    }
                    line.extend(ws);
                    w += ww;
                    content = true;
                }
                sp = false;
            }
        }
    }
    if content {
        lines.push(line);
    }
    lines
}

/// Hard-split one line at `width` columns (no word logic; keeps spacing intact).
pub fn split_line(line: &[Span], width: usize) -> Vec<Line> {
    let width = width.max(4);
    let mut out: Vec<Line> = Vec::new();
    let mut cur: Line = Vec::new();
    let mut w = 0usize;
    for s in line {
        for ch in s.text.chars() {
            let cw = ch.width().unwrap_or(0);
            if w + cw > width && w > 0 {
                out.push(std::mem::take(&mut cur));
                w = 0;
            }
            push_char(&mut cur, ch, s.style);
            w += cw;
        }
    }
    out.push(cur);
    out
}

/// Split a span list into lines at embedded '\n' characters.
pub fn split_on_newline(spans: &[Span]) -> Vec<Line> {
    let mut lines: Vec<Line> = vec![Vec::new()];
    for s in spans {
        let mut parts = s.text.split('\n');
        if let Some(first) = parts.next() {
            if !first.is_empty() {
                lines.last_mut().unwrap().push(Span::new(first, s.style));
            }
        }
        for p in parts {
            lines.push(Vec::new());
            if !p.is_empty() {
                lines.last_mut().unwrap().push(Span::new(p, s.style));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::line_text;

    fn s(t: &str) -> Vec<Span> {
        vec![Span::plain(t)]
    }

    #[test]
    fn wraps_words() {
        let l = wrap(&s("aaa bbb ccc ddd eee"), 11, &[], &[]);
        let t: Vec<String> = l.iter().map(|x| line_text(x)).collect();
        assert_eq!(t, vec!["aaa bbb ccc", "ddd eee"]);
    }

    #[test]
    fn hanging_prefix() {
        let l = wrap(
            &s("aaa bbb ccc"),
            12,
            &[Span::plain("- ")],
            &[Span::plain("  ")],
        );
        let t: Vec<String> = l.iter().map(|x| line_text(x)).collect();
        assert_eq!(t, vec!["- aaa bbb", "  ccc"]);
    }

    #[test]
    fn long_word_is_split() {
        let l = wrap(&s("abcdefghijklmnopqrstuvwxyz"), 10, &[], &[]);
        assert!(l.len() >= 3);
        assert!(l.iter().all(|x| line_text(x).chars().count() <= 10));
    }

    #[test]
    fn explicit_break() {
        let l = wrap(&s("a\nb"), 20, &[], &[]);
        assert_eq!(l.len(), 2);
    }
}
