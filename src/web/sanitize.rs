//! Allow-list HTML sanitizer for raw HTML found in Markdown and for `.html` docs.
//! Anything not explicitly allowed is dropped (scripts, styles, iframes, event handlers, `javascript:` URLs…).

use crate::render::html::{decode_entities, escape, lex, parse_attrs, Tok};

const ALLOWED: &[&str] = &[
    "a",
    "abbr",
    "article",
    "aside",
    "b",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "picture",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "source",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];
const VOID: &[&str] = &["br", "hr", "img", "col", "source", "wbr"];
const SKIP_CONTENT: &[&str] = &[
    "iframe", "object", "embed", "noscript", "template", "svg", "math", "textarea", "select",
    "title", "head", "audio", "video", "canvas", "script", "style",
];
const GLOBAL_ATTRS: &[&str] = &[
    "title", "align", "valign", "width", "height", "colspan", "rowspan", "open", "start", "alt",
    "lang", "dir",
];

fn static_name(n: &str) -> Option<&'static str> {
    ALLOWED.iter().find(|a| **a == n).copied()
}

fn is_void(n: &str) -> bool {
    VOID.contains(&n)
}

/// True if `url` may appear in `href`/`src`.
pub fn safe_url(url: &str, image: bool) -> bool {
    let u: String = url
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    match u.find(':') {
        Some(i)
            if u[..i]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '.' || c == '-')
                && !u[..i].is_empty() =>
        {
            let scheme = &u[..i];
            match scheme {
                "http" | "https" => true,
                "mailto" | "tel" => !image,
                "data" => {
                    image
                        && [
                            "data:image/png",
                            "data:image/jpeg",
                            "data:image/jpg",
                            "data:image/gif",
                            "data:image/webp",
                        ]
                        .iter()
                        .any(|p| u.starts_with(p))
                        && u.contains(";base64,")
                }
                _ => false,
            }
        }
        _ => true, // relative, //host, #anchor, ?query
    }
}

fn safe_token(v: &str) -> bool {
    !v.is_empty()
        && v.len() < 100
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.' | ' '))
}

pub struct Sanitizer {
    stack: Vec<&'static str>,
    skip: Option<(String, usize)>,
}

impl Default for Sanitizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Sanitizer {
    pub fn new() -> Self {
        Sanitizer {
            stack: Vec::new(),
            skip: None,
        }
    }

    /// Sanitize a chunk; state (open tags) carries over between calls. `map` rewrites relative URLs.
    pub fn feed(&mut self, html: &str, map: &dyn Fn(&str, bool) -> Option<String>) -> String {
        let mut out = String::new();
        for t in lex(html) {
            if let Some((name, depth)) = self.skip.as_mut() {
                match &t {
                    Tok::Open {
                        name: n,
                        self_close: false,
                        ..
                    } if n == name => *depth += 1,
                    Tok::Close(n) if n == name => {
                        if *depth == 0 {
                            self.skip = None;
                        } else {
                            *depth -= 1;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match t {
                Tok::Text(s) => out.push_str(&escape(&decode_entities(&s))),
                Tok::Open {
                    name,
                    attrs,
                    self_close,
                } => {
                    if SKIP_CONTENT.contains(&name.as_str()) {
                        if !self_close {
                            self.skip = Some((name, 0));
                        }
                        continue;
                    }
                    let Some(tag) = static_name(&name) else {
                        continue;
                    };
                    out.push('<');
                    out.push_str(tag);
                    for (k, v) in parse_attrs(&attrs) {
                        self.attr(&mut out, tag, &k, &v, map);
                    }
                    if tag == "a" {
                        out.push_str(" rel=\"noopener noreferrer\"");
                    }
                    out.push('>');
                    if !is_void(tag) {
                        if self_close {
                            out.push_str(&format!("</{tag}>"));
                        } else {
                            self.stack.push(tag);
                        }
                    }
                }
                Tok::Close(name) => {
                    if let Some(pos) = self.stack.iter().rposition(|x| *x == name) {
                        while self.stack.len() > pos {
                            let t = self.stack.pop().unwrap();
                            out.push_str(&format!("</{t}>"));
                        }
                    }
                }
            }
        }
        out
    }

    fn attr(
        &self,
        out: &mut String,
        tag: &str,
        k: &str,
        v: &str,
        map: &dyn Fn(&str, bool) -> Option<String>,
    ) {
        match (tag, k) {
            ("a", "href") => {
                let u = map(v, false).unwrap_or_else(|| v.to_string());
                if safe_url(&u, false) {
                    out.push_str(&format!(" href=\"{}\"", escape(&u)));
                    if u.starts_with("http://") || u.starts_with("https://") {
                        out.push_str(" target=\"_blank\"");
                    }
                }
            }
            ("img", "src") | ("source", "src") => {
                let u = map(v, true).unwrap_or_else(|| v.to_string());
                if safe_url(&u, true) {
                    out.push_str(&format!(" src=\"{}\"", escape(&u)));
                    if tag == "img" {
                        out.push_str(" loading=\"lazy\"");
                    }
                }
            }
            ("a", "name") | (_, "id") => {
                if safe_token(v) {
                    out.push_str(&format!(" {k}=\"{}\"", escape(v)));
                }
            }
            (_, "class") => {
                if safe_token(v) {
                    out.push_str(&format!(" class=\"{}\"", escape(v)));
                }
            }
            _ if GLOBAL_ATTRS.contains(&k) => out.push_str(&format!(" {k}=\"{}\"", escape(v))),
            _ => {}
        }
    }

    /// Close everything still open.
    pub fn finish(&mut self) -> String {
        let mut out = String::new();
        while let Some(t) = self.stack.pop() {
            out.push_str(&format!("</{t}>"));
        }
        self.skip = None;
        out
    }
}

/// Sanitize a whole HTML document (uses only the `<body>` if present).
pub fn sanitize_document(html: &str, map: &dyn Fn(&str, bool) -> Option<String>) -> String {
    let lower = html.to_ascii_lowercase();
    let body = match lower.find("<body") {
        Some(i) => {
            let start = html[i..].find('>').map_or(i, |k| i + k + 1);
            let end = lower.rfind("</body").unwrap_or(html.len());
            &html[start..end.max(start)]
        }
        None => html,
    };
    let mut s = Sanitizer::new();
    let mut out = s.feed(body, map);
    out.push_str(&s.finish());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn san(h: &str) -> String {
        let mut s = Sanitizer::new();
        let mut o = s.feed(h, &|_, _| None);
        o.push_str(&s.finish());
        o
    }

    #[test]
    fn drops_scripts_handlers_and_bad_urls() {
        let o = san(
            r#"<p onclick="x()">hi <script>alert(1)</script><b>b</b> <a href="javascript:alert(1)">l</a> <a href="https://x.y">ok</a> <img src="x.png" onerror="boom()"> <iframe src="//e.vil"></iframe><style>a{}</style></p>"#,
        );
        assert!(
            !o.contains("script")
                && !o.contains("onclick")
                && !o.contains("onerror")
                && !o.contains("javascript")
                && !o.contains("iframe")
                && !o.contains("a{}"),
            "{o}"
        );
        assert!(
            o.contains("<p>hi ")
                && o.contains("<b>b</b>")
                && o.contains("href=\"https://x.y\"")
                && o.contains("target=\"_blank\""),
            "{o}"
        );
        assert!(o.contains("<img src=\"x.png\" loading=\"lazy\">"), "{o}");
    }

    #[test]
    fn balances_tags_across_chunks() {
        let mut s = Sanitizer::new();
        let mut o = s.feed("<details><summary>S</summary>", &|_, _| None);
        o.push_str(&s.feed("<b>x", &|_, _| None));
        o.push_str(&s.finish());
        assert_eq!(o, "<details><summary>S</summary><b>x</b></details>");
        assert_eq!(san("a</div>b"), "ab");
    }

    #[test]
    fn data_urls_only_for_images() {
        assert!(safe_url("data:image/png;base64,AAAA", true));
        assert!(!safe_url("data:text/html;base64,AAAA", true));
        assert!(!safe_url("data:image/png;base64,AAAA", false));
        assert!(!safe_url(" JaVa\tScRiPt:alert(1)", false));
        assert!(
            safe_url("docs/a.md#x", false)
                && safe_url("#top", false)
                && safe_url("mailto:a@b.c", false)
        );
    }

    #[test]
    fn escapes_text_and_attributes() {
        let o = san(r#"<a href='/x?a=1&b="2"' title="a&quot;b<c">t &lt;script&gt;</a>"#);
        assert!(
            o.contains("&amp;b=&quot;2&quot;")
                && o.contains("t &lt;script&gt;")
                && !o.contains("<script"),
            "{o}"
        );
    }

    #[test]
    fn document_body_only() {
        let o = sanitize_document(
            "<html><head><title>T</title></head><body><h1>H</h1><p>x</p></body></html>",
            &|_, _| None,
        );
        assert_eq!(o, "<h1>H</h1><p>x</p>");
    }
}
