//! Markdown → HTML for the web UI: mermaid blocks, server-side syntax highlighting, heading anchors + TOC,
//! GitHub alerts, link/image rewriting and sanitised inline HTML.

use super::sanitize::{safe_url, Sanitizer};
use crate::render::highlight::highlight_html;
use crate::render::html::escape;
use crate::render::markdown::strip_front_matter;
use pulldown_cmark::{
    html::push_html, BlockQuoteKind, CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd,
};
use std::collections::HashMap;

pub struct TocItem {
    pub level: u8,
    pub id: String,
    pub text: String,
}

pub struct Rendered {
    pub html: String,
    pub toc: Vec<TocItem>,
    pub title: Option<String>,
    pub mermaid: bool,
    pub words: usize,
}

pub fn slugify(s: &str) -> String {
    let mut o = String::new();
    let mut dash = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            o.extend(c.to_lowercase());
            dash = false;
        } else if (c.is_whitespace() || c == '-' || c == '_') && !o.is_empty() && !dash {
            o.push('-');
            dash = true;
        }
    }
    let o = o.trim_end_matches('-').to_string();
    if o.is_empty() {
        "section".to_string()
    } else {
        o
    }
}

type Ev<'a> = Event<'a>;
type HeadBuf<'a> = Option<(u8, Vec<Ev<'a>>, String)>;

fn emit<'a>(out: &mut Vec<Ev<'a>>, heading: &mut HeadBuf<'a>, ev: Ev<'a>) {
    match heading {
        Some((_, buf, _)) => buf.push(ev),
        None => out.push(ev),
    }
}

fn html_ev<'a>(s: String) -> Ev<'a> {
    Event::Html(CowStr::from(s))
}

fn code_block_html(lang: Option<&str>, code: &str) -> (String, bool) {
    let code = code.trim_end_matches('\n');
    if lang.is_some_and(|l| {
        l.split_whitespace()
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("mermaid"))
    }) {
        return (
            format!(
                "<pre class=\"mermaid\" data-src=\"{}\">{}</pre>\n",
                escape(code),
                escape(code)
            ),
            true,
        );
    }
    let shown = lang
        .and_then(|l| {
            l.split(|c: char| c.is_whitespace() || c == ',' || c == '{')
                .find(|w| !w.is_empty())
        })
        .unwrap_or("text");
    let body = highlight_html(lang, code);
    (
        format!(
            "<div class=\"codeblock\"><div class=\"codebar\"><span>{}</span><button class=\"copy\" type=\"button\">Copy</button></div><pre class=\"code\"><code>{}</code></pre></div>\n",
            escape(shown),
            body
        ),
        false,
    )
}

/// `map(url, is_image)` may return a replacement for relative URLs.
pub fn render_markdown(src: &str, map: &dyn Fn(&str, bool) -> Option<String>) -> Rendered {
    let src = strip_front_matter(src);
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut out: Vec<Ev> = Vec::new();
    let mut san = Sanitizer::new();
    let mut html_buf = String::new();
    let mut code: Option<(Option<String>, String)> = None;
    let mut heading: HeadBuf = None;
    let mut toc: Vec<TocItem> = Vec::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut title: Option<String> = None;
    let mut mermaid = false;
    let mut words = 0usize;

    for ev in Parser::new_ext(src, opts) {
        if let Event::Html(h) | Event::InlineHtml(h) = &ev {
            if code.is_none() {
                html_buf.push_str(h);
                continue;
            }
        }
        if !html_buf.is_empty() {
            let s = san.feed(&html_buf, map);
            html_buf.clear();
            if !s.is_empty() {
                emit(&mut out, &mut heading, html_ev(s));
            }
        }
        match ev {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(l) if !l.trim().is_empty() => Some(l.to_string()),
                    _ => None,
                };
                code = Some((lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, text)) = code.take() {
                    let (h, m) = code_block_html(lang.as_deref(), &text);
                    mermaid |= m;
                    emit(&mut out, &mut heading, html_ev(h));
                }
            }
            Event::Text(t) if code.is_some() => {
                if let Some((_, buf)) = code.as_mut() {
                    buf.push_str(&t);
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some((level as u8, Vec::new(), String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, buf, text)) = heading.take() {
                    let text = text.trim().to_string();
                    let base = slugify(&text);
                    let n = ids.entry(base.clone()).or_insert(0);
                    let id = if *n == 0 {
                        base.clone()
                    } else {
                        format!("{base}-{n}")
                    };
                    *n += 1;
                    let mut inner = String::new();
                    push_html(&mut inner, buf.into_iter());
                    if level == 1 && title.is_none() {
                        title = Some(text.clone());
                    }
                    if (2..=4).contains(&level) {
                        toc.push(TocItem {
                            level,
                            id: id.clone(),
                            text,
                        });
                    }
                    out.push(html_ev(format!(
                        "<h{level} id=\"{id}\">{inner}<a class=\"anchor\" href=\"#{id}\" aria-label=\"Link to this section\">#</a></h{level}>\n",
                        id = escape(&id)
                    )));
                }
            }
            Event::Text(t) => {
                words += t.split_whitespace().count();
                if let Some((_, _, txt)) = heading.as_mut() {
                    txt.push_str(&t);
                }
                emit(&mut out, &mut heading, Event::Text(t));
            }
            Event::Code(t) => {
                if let Some((_, _, txt)) = heading.as_mut() {
                    txt.push_str(&t);
                }
                emit(&mut out, &mut heading, Event::Code(t));
            }
            Event::Start(Tag::Link {
                dest_url,
                title: ttl,
                ..
            }) => {
                let mut u = map(&dest_url, false).unwrap_or_else(|| dest_url.to_string());
                if !safe_url(&u, false) {
                    u = "#".into();
                }
                let ext = u.starts_with("http://") || u.starts_with("https://");
                let t = if ttl.is_empty() {
                    String::new()
                } else {
                    format!(" title=\"{}\"", escape(&ttl))
                };
                let x = if ext {
                    " target=\"_blank\" rel=\"noopener noreferrer\""
                } else {
                    ""
                };
                emit(
                    &mut out,
                    &mut heading,
                    html_ev(format!("<a href=\"{}\"{t}{x}>", escape(&u))),
                );
            }
            Event::End(TagEnd::Link) => emit(&mut out, &mut heading, html_ev("</a>".into())),
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title: ttl,
                id,
            }) => {
                let mut u = map(&dest_url, true).unwrap_or_else(|| dest_url.to_string());
                if !safe_url(&u, true) {
                    u.clear();
                }
                emit(
                    &mut out,
                    &mut heading,
                    Event::Start(Tag::Image {
                        link_type,
                        dest_url: CowStr::from(u),
                        title: ttl,
                        id,
                    }),
                );
            }
            Event::Start(Tag::BlockQuote(Some(kind))) => {
                let (cls, label) = match kind {
                    BlockQuoteKind::Note => ("note", "Note"),
                    BlockQuoteKind::Tip => ("tip", "Tip"),
                    BlockQuoteKind::Important => ("important", "Important"),
                    BlockQuoteKind::Warning => ("warning", "Warning"),
                    BlockQuoteKind::Caution => ("caution", "Caution"),
                };
                emit(
                    &mut out,
                    &mut heading,
                    html_ev(format!(
                        "<div class=\"alert alert-{cls}\"><p class=\"alert-title\">{label}</p>"
                    )),
                );
            }
            Event::End(TagEnd::BlockQuote(Some(_))) => {
                emit(&mut out, &mut heading, html_ev("</div>".into()))
            }
            Event::Start(Tag::Table(a)) => {
                emit(
                    &mut out,
                    &mut heading,
                    html_ev("<div class=\"table-wrap\">".into()),
                );
                emit(&mut out, &mut heading, Event::Start(Tag::Table(a)));
            }
            Event::End(TagEnd::Table) => {
                emit(&mut out, &mut heading, Event::End(TagEnd::Table));
                emit(&mut out, &mut heading, html_ev("</div>".into()));
            }
            other => emit(&mut out, &mut heading, other),
        }
    }
    if !html_buf.is_empty() {
        let s = san.feed(&html_buf, map);
        out.push(html_ev(s));
    }
    let tail = san.finish();
    if !tail.is_empty() {
        out.push(html_ev(tail));
    }
    let mut html = String::new();
    push_html(&mut html, out.into_iter());
    Rendered {
        html,
        toc,
        title,
        mermaid,
        words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(src: &str) -> Rendered {
        render_markdown(src, &|u, _| {
            if u == "docs/api.md" {
                Some("/d/tool/api".into())
            } else {
                None
            }
        })
    }

    #[test]
    fn headings_toc_and_anchor_ids() {
        let x = r("# Title\n\n## Install\n\ntext\n\n## Install\n\n### Sub `code`\n");
        assert_eq!(x.title.as_deref(), Some("Title"));
        let ids: Vec<&str> = x.toc.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["install", "install-1", "sub-code"]);
        assert!(
            x.html
                .contains("<h2 id=\"install\">Install<a class=\"anchor\" href=\"#install\""),
            "{}",
            x.html
        );
        assert!(x.html.contains("<h1 id=\"title\">"), "{}", x.html);
    }

    #[test]
    fn mermaid_and_highlighted_code() {
        let x = r("```mermaid\ngraph TD; A-->B;\n```\n\n```rust\nfn main() {}\n```\n\n```\nplain <b>\n```\n");
        assert!(x.mermaid);
        assert!(
            x.html.contains(
                "<pre class=\"mermaid\" data-src=\"graph TD; A--&gt;B;\">graph TD; A--&gt;B;</pre>"
            ),
            "{}",
            x.html
        );
        assert!(x.html.contains("<span class=\"s-"), "{}", x.html);
        assert!(
            x.html.contains("<span>rust</span>") && x.html.contains("<span>text</span>"),
            "{}",
            x.html
        );
        assert!(x.html.contains("plain &lt;b&gt;"), "{}", x.html);
    }

    #[test]
    fn links_rewritten_and_unsafe_urls_neutralised() {
        let x = r("[a](docs/api.md) [b](https://x.y \"T\") [c](javascript:alert(1)) ![i](x.png) ![bad](javascript:1)");
        assert!(
            x.html.contains("<a href=\"/d/tool/api\">a</a>"),
            "{}",
            x.html
        );
        assert!(
            x.html.contains(
                "href=\"https://x.y\" title=\"T\" target=\"_blank\" rel=\"noopener noreferrer\""
            ),
            "{}",
            x.html
        );
        assert!(
            x.html.contains("<a href=\"#\">c</a>") && !x.html.contains("javascript"),
            "{}",
            x.html
        );
        assert!(
            x.html.contains("<img src=\"x.png\" alt=\"i\" />"),
            "{}",
            x.html
        );
    }

    #[test]
    fn raw_html_is_sanitised_and_balanced() {
        let x = r("<p align=\"center\"><img src=\"a.png\" onerror=\"x()\"></p>\n\n<details>\n<summary>S</summary>\n\nbody **b**\n\n</details>\n\n<script>alert(1)</script>\n");
        assert!(
            !x.html.contains("script") && !x.html.contains("onerror"),
            "{}",
            x.html
        );
        assert!(
            x.html.contains("<details>")
                && x.html.contains("</details>")
                && x.html.contains("<strong>b</strong>"),
            "{}",
            x.html
        );
    }

    #[test]
    fn alerts_tables_tasks() {
        let x = r("> [!WARNING]\n> careful\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] done\n- [ ] todo\n");
        assert!(
            x.html.contains(
                "<div class=\"alert alert-warning\"><p class=\"alert-title\">Warning</p>"
            ),
            "{}",
            x.html
        );
        assert!(
            x.html.contains("<div class=\"table-wrap\"><table>")
                && x.html.contains("</table>\n</div>"),
            "{}",
            x.html
        );
        assert!(x.html.contains("type=\"checkbox\""), "{}", x.html);
    }

    #[test]
    fn front_matter_skipped_and_words_counted() {
        let x = r("---\ntitle: t\n---\n# H\n\none two three\n");
        assert!(!x.html.contains("title: t"));
        assert!(x.words >= 4);
    }
}
