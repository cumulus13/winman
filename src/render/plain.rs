//! Plain-text renderer with light structure highlighting, plus a `--help` output renderer.

use super::theme::Theme;
use super::wrap::split_line;
use super::{Line, Span};

fn is_heading_caps(t: &str) -> bool {
    let n = t.chars().filter(|c| c.is_alphabetic()).count();
    n >= 3
        && t.chars().count() <= 60
        && !t.chars().any(|c| c.is_lowercase())
        && !t.ends_with('.')
        && t.chars().next().is_some_and(|c| c.is_alphabetic())
}

fn is_underline(t: &str, ch: char) -> bool {
    let t = t.trim();
    t.len() >= 3 && t.chars().all(|c| c == ch)
}

fn linkify(text: &str, base: super::Style, th: &Theme) -> Vec<Span> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("http://").or_else(|| rest.find("https://")) {
        if i > 0 {
            out.push(Span::new(&rest[..i], base));
        }
        let tail = &rest[i..];
        let end = tail
            .find(|c: char| c.is_whitespace() || c == ')' || c == '>' || c == '"')
            .unwrap_or(tail.len());
        out.push(Span::new(&tail[..end], th.link));
        rest = &tail[end..];
    }
    if !rest.is_empty() {
        out.push(Span::new(rest, base));
    }
    out
}

pub fn render(src: &str, th: &Theme, width: usize) -> Vec<Line> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out: Vec<Line> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i].replace('\t', "    ");
        let t = raw.trim();
        let next = lines.get(i + 1).map(|s| s.trim()).unwrap_or("");
        let (spans, skip_next): (Vec<Span>, bool) =
            if !t.is_empty() && is_underline(next, '=') && next.len() + 2 >= t.len() {
                (vec![Span::new(raw.clone(), th.h1)], true)
            } else if !t.is_empty()
                && is_underline(next, '-')
                && next.len() + 2 >= t.len()
                && !t.starts_with('-')
            {
                (vec![Span::new(raw.clone(), th.h2)], true)
            } else if raw.starts_with(|c: char| !c.is_whitespace()) && is_heading_caps(t) {
                (vec![Span::new(raw.clone(), th.h1)], false)
            } else {
                (linkify(&raw, th.text, th), false)
            };
        for l in split_line(&spans, width) {
            out.push(l);
        }
        i += if skip_next { 2 } else { 1 };
    }
    out
}

/// Render the output of `tool --help`: headings, flags and arguments get colour.
pub fn render_help(src: &str, th: &Theme, width: usize) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for raw in src.lines() {
        let raw = raw.replace('\t', "    ");
        let t = raw.trim();
        let mut spans: Vec<Span> = Vec::new();
        let at_col0 = raw.starts_with(|c: char| !c.is_whitespace());
        if !t.is_empty()
            && at_col0
            && (is_heading_caps(t) || (t.ends_with(':') && t.chars().count() <= 40))
        {
            spans.push(Span::new(raw.clone(), th.h2));
        } else if t.to_ascii_lowercase().starts_with("usage:") {
            let (head, tail) = raw.split_at(raw.to_ascii_lowercase().find("usage:").unwrap() + 6);
            spans.push(Span::new(head.to_string(), th.h2));
            spans.extend(tokenize_options(tail, th, true));
        } else {
            spans.extend(tokenize_options(&raw, th, false));
        }
        out.extend(split_line(&spans, width));
    }
    out
}

fn tokenize_options(s: &str, th: &Theme, whole: bool) -> Vec<Span> {
    // Option column = text up to the first run of 2+ spaces after the leading indent.
    let indent = s.len() - s.trim_start().len();
    let body = &s[indent..];
    let split = if whole {
        body.len()
    } else {
        body.find("  ").unwrap_or(0)
    };
    let is_opt_line = body.starts_with('-') || whole;
    let mut spans = vec![Span::plain(" ".repeat(indent))];
    let (opt_part, rest) = if is_opt_line {
        body.split_at(split)
    } else {
        ("", body)
    };
    let mut cur = String::new();
    let flush = |cur: &mut String, spans: &mut Vec<Span>| {
        if cur.is_empty() {
            return;
        }
        let w = cur.trim();
        let style = if w.starts_with("--")
            || (w.starts_with('-') && w.len() > 1 && !w.starts_with("- "))
        {
            th.flag
        } else if (w.starts_with('<') && w.contains('>')) || (w.starts_with('[') && w.contains(']'))
        {
            th.arg
        } else {
            th.text
        };
        spans.push(Span::new(std::mem::take(cur), style));
    };
    for ch in opt_part.chars() {
        if ch == ' ' || ch == ',' {
            flush(&mut cur, &mut spans);
            spans.push(Span::plain(ch.to_string()));
        } else {
            cur.push(ch);
        }
    }
    flush(&mut cur, &mut spans);
    spans.extend(linkify(rest, th.text, th));
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{line_text, theme};

    #[test]
    fn headings_and_links() {
        let th = theme::by_name("fruity").unwrap();
        let l = render("INTRO\n\nTitle\n=====\nsee https://a.b/c.", &th, 40);
        assert_eq!(line_text(&l[0]), "INTRO");
        assert_eq!(l[0][0].style.fg, th.h1.fg);
        let last = l.last().unwrap();
        assert!(last
            .iter()
            .any(|s| s.style == th.link && s.text == "https://a.b/c."));
    }

    #[test]
    fn help_flags_colored() {
        let th = theme::by_name("fruity").unwrap();
        let l = render_help(
            "Usage: tool [OPTIONS]\n\nOptions:\n  -v, --verbose   be loud\n",
            &th,
            80,
        );
        let opt = &l[3];
        assert!(
            opt.iter()
                .any(|s| s.text == "--verbose" && s.style == th.flag),
            "{opt:?}"
        );
        assert!(opt.iter().any(|s| s.text == "-v" && s.style == th.flag));
    }
}
