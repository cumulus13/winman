//! Terminal-renderer output (`Vec<Line>`) → HTML for man pages, text and `--help` docs.
//! Styles are mapped to CSS classes so the light/dark themes both stay readable.

use crate::render::html::escape;
use crate::render::theme::Theme;
use crate::render::{Line, Style};

fn class_of(st: &Style, th: &Theme) -> String {
    let exact = [
        (th.h1, "t-h1"),
        (th.h2, "t-h2"),
        (th.h3, "t-h3"),
        (th.h4, "t-h4"),
        (th.flag, "t-flag"),
        (th.arg, "t-arg"),
        (th.link, "t-link"),
        (th.code, "t-code"),
        (th.url, "t-dim"),
        (th.quote, "t-quote"),
        (th.bullet, "t-bullet"),
        (th.bold, "t-b"),
        (th.italic, "t-i"),
    ];
    let plain_bg = |s: &Style| Style { bg: None, ..*s };
    for (s, c) in exact {
        if plain_bg(st) == s {
            return c.to_string();
        }
    }
    // same colour, extra attributes (e.g. bold + italic)
    for (s, c) in exact {
        if st.fg.is_some() && st.fg == s.fg {
            return c.to_string();
        }
    }
    let mut cls: Vec<&str> = Vec::new();
    if st.bold {
        cls.push("t-b");
    }
    if st.italic {
        cls.push("t-i");
    }
    if st.underline {
        cls.push("t-u");
    }
    cls.join(" ")
}

/// Heading text of a line that is just a section title (man `SH`/`SS`, text-file titles), with its level (2 or 3).
fn heading_of(line: &Line, th: &Theme) -> Option<(u8, String)> {
    let mut found: Option<(u8, String)> = None;
    for s in line {
        if s.text.trim().is_empty() {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let st = Style {
            bg: None,
            ..s.style
        };
        let level = if st == th.h1 {
            2
        } else if st == th.h2 {
            3
        } else {
            return None;
        };
        found = Some((level, s.text.trim().to_string()));
    }
    found
}

/// Returns the HTML plus a table of contents `(level, id, text)` built from the section titles.
pub fn lines_to_html(lines: &[Line], th: &Theme) -> (String, Vec<(u8, String, String)>) {
    let mut out = String::new();
    let mut toc: Vec<(u8, String, String)> = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for l in lines {
        if let Some((level, text)) = heading_of(l, th) {
            let base = super::md::slugify(&text);
            let n = seen.entry(base.clone()).or_insert(0);
            let id = if *n == 0 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            *n += 1;
            out.push_str(&format!("<a id=\"{}\"></a>", escape(&id)));
            toc.push((level, id, text));
        }
        let mut cur: Option<(String, String)> = None;
        let flush = |out: &mut String, cur: &mut Option<(String, String)>| {
            if let Some((c, t)) = cur.take() {
                if c.is_empty() {
                    out.push_str(&escape(&t));
                } else {
                    out.push_str(&format!("<span class=\"{c}\">{}</span>", escape(&t)));
                }
            }
        };
        for s in l {
            let c = if s.style.is_plain() || s.style == th.text {
                String::new()
            } else {
                class_of(&s.style, th)
            };
            match cur.as_mut() {
                Some((cc, t)) if *cc == c => t.push_str(&s.text),
                _ => {
                    flush(&mut out, &mut cur);
                    cur = Some((c, s.text.clone()));
                }
            }
        }
        flush(&mut out, &mut cur);
        out.push('\n');
    }
    (out, toc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{theme, Span};

    #[test]
    fn maps_styles_to_classes_and_escapes() {
        let th = theme::by_name("fruity").unwrap();
        let lines = vec![
            vec![Span::new("NAME", th.h1), Span::plain(" x<y")],
            vec![
                Span::new("--flag", th.flag),
                Span::new(" ", th.text),
                Span::new("<arg>", th.arg),
            ],
            vec![Span::new("both", th.bold.merge(th.italic))],
            vec![Span::new("OPTIONS", th.h1)],
            vec![Span::plain("  "), Span::new("Sub", th.h2)],
        ];
        let (h, toc) = lines_to_html(&lines, &th);
        assert_eq!(
            toc,
            vec![
                (2u8, "options".to_string(), "OPTIONS".to_string()),
                (3u8, "sub".to_string(), "Sub".to_string())
            ]
        );
        assert!(
            h.contains("<span class=\"t-h1\">NAME</span> x&lt;y\n"),
            "{h}"
        );
        assert!(
            h.contains("--flag</span> <span class=\"t-arg\">&lt;arg&gt;</span>"),
            "{h}"
        );
        assert!(
            h.contains("class=\"t-b") || h.contains("class=\"t-i") || h.contains("class=\"t-h4"),
            "{h}"
        );
    }
}
