//! In-memory full-text index for the web UI (AND of words; label > description > body ranking).

use crate::index::{self, Doc, Format};
use crate::render::html::{escape, strip_tags};
use crate::render::{roff, theme::Theme};
use regex::{Regex, RegexBuilder};

pub struct Entry {
    idx: usize,
    label_l: String,
    desc_l: String,
    text: String,
    text_l: String,
}

pub struct Index {
    entries: Vec<Entry>,
}

pub struct Hit {
    pub idx: usize,
    #[allow(dead_code)]
    pub score: i64,
    pub snippet: String,
}

const MAX_TEXT: usize = 600_000;

fn doc_text(d: &Doc, th: &Theme) -> String {
    let Ok(raw) = index::load(d) else {
        return String::new();
    };
    let t = match d.format {
        Format::Man => roff::render(&raw, th, 200)
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
        Format::Html => strip_tags(&raw),
        _ => raw,
    };
    if t.len() > MAX_TEXT {
        t.chars().take(MAX_TEXT).collect()
    } else {
        t
    }
}

pub fn build(docs: &[Doc], th: &Theme) -> Index {
    let n = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(8);
    let chunk = docs.len().div_ceil(n).max(1);
    let mut entries: Vec<Entry> = Vec::with_capacity(docs.len());
    std::thread::scope(|s| {
        let handles: Vec<_> = docs
            .chunks(chunk)
            .enumerate()
            .map(|(ci, part)| {
                s.spawn(move || {
                    part.iter()
                        .enumerate()
                        .map(|(i, d)| {
                            let text = doc_text(d, th);
                            Entry {
                                idx: ci * chunk + i,
                                label_l: d.label.to_lowercase(),
                                desc_l: index::describe(d).to_lowercase(),
                                text_l: text.to_lowercase(),
                                text,
                            }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            if let Ok(v) = h.join() {
                entries.extend(v);
            }
        }
    });
    Index { entries }
}

fn token_regex(toks: &[String]) -> Option<Regex> {
    if toks.is_empty() {
        return None;
    }
    let alt = toks
        .iter()
        .map(|t| regex::escape(t))
        .collect::<Vec<_>>()
        .join("|");
    RegexBuilder::new(&alt).case_insensitive(true).build().ok()
}

fn snippet(text: &str, re: &Regex, markdown: bool) -> String {
    let (start, end) = match re.find(text) {
        Some(m) => {
            let s = text[..m.start()]
                .char_indices()
                .rev()
                .nth(70)
                .map_or(0, |(i, _)| i);
            let e = text[m.end()..]
                .char_indices()
                .nth(120)
                .map_or(text.len(), |(i, _)| m.end() + i);
            (s, e)
        }
        None => (
            0,
            text.char_indices().nth(180).map_or(text.len(), |(i, _)| i),
        ),
    };
    let mut w = text[start..end].replace(['\n', '\r', '\t'], " ");
    if markdown {
        static LINK: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
        let link =
            LINK.get_or_init(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("valid regex"));
        w = link.replace_all(&w, "$1").into_owned();
        w = w.replace(['`', '*', '#', '>', '|'], "");
    }
    let w = w.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut last = 0;
    for m in re.find_iter(&w) {
        out.push_str(&escape(&w[last..m.start()]));
        out.push_str("<mark>");
        out.push_str(&escape(m.as_str()));
        out.push_str("</mark>");
        last = m.end();
    }
    out.push_str(&escape(&w[last..]));
    if end < text.len() {
        out.push('…');
    }
    out
}

// ------------------------------------------------------------------ query syntax

/// Kind of a raw query token (used to build "remove this filter" links).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tk {
    Scope,
    Fmt,
    Word,
}

/// A parsed search query.
///
/// Syntax: `words`, `"exact phrase"`, `!excluded`, `fmt:md|man|html|text|help`,
/// `in:SCOPE` / `tool:SCOPE`, and as the *first* word `SCOPE:words` where SCOPE is a tool name
/// (or unique prefix) or a document path such as `tool/usage`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub terms: Vec<String>,
    pub phrases: Vec<String>,
    pub exclude: Vec<String>,
    pub fmt: Option<Format>,
    pub fmt_bad: Option<String>,
    /// (scope text as typed, implicit `scope:` shorthand?)
    pub scope: Option<(String, bool)>,
    tokens: Vec<(Tk, String)>,
}

impl Parsed {
    /// Positive search words: terms and phrases.
    pub fn positives(&self) -> Vec<String> {
        self.terms
            .iter()
            .chain(self.phrases.iter())
            .cloned()
            .collect()
    }

    /// The query text without tokens of kind `drop` (for "remove filter" links).
    pub fn without(&self, drop: Tk) -> String {
        self.tokens
            .iter()
            .filter(|t| t.0 != drop)
            .map(|t| t.1.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn split_raw(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inq = false;
    for c in q.chars() {
        if c == '"' {
            inq = !inq;
            cur.push(c);
        } else if c.is_whitespace() && !inq {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn is_key(k: &str) -> bool {
    !k.is_empty()
        && k.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'))
}

fn add_word(p: &mut Parsed, body: &str, neg: bool) {
    if let Some(rest) = body.strip_prefix('"') {
        let phrase = rest.trim_end_matches('"').trim().to_lowercase();
        if phrase.is_empty() {
            return;
        }
        if neg {
            p.exclude.push(phrase);
        } else {
            p.phrases.push(phrase);
        }
    } else {
        let w = body.to_lowercase();
        if w.is_empty() {
            return;
        }
        if neg {
            p.exclude.push(w);
        } else {
            p.terms.push(w);
        }
    }
}

pub fn parse(q: &str) -> Parsed {
    parse_with(q, true)
}

/// `implicit`: allow the `scope:words` shorthand on the first word.
pub fn parse_with(q: &str, implicit: bool) -> Parsed {
    let mut p = Parsed::default();
    for (i, raw) in split_raw(q).into_iter().enumerate() {
        let (neg, body) = match raw.strip_prefix('!') {
            Some(r) if !r.is_empty() => (true, r.to_string()),
            _ => (false, raw.clone()),
        };
        if !neg && !body.starts_with('"') {
            if let Some((k, v)) = body.split_once(':') {
                if is_key(k) {
                    match k.to_lowercase().as_str() {
                        "fmt" | "format" | "type" => {
                            if !v.is_empty() {
                                match Format::parse(v) {
                                    Some(f) => p.fmt = Some(f),
                                    None => p.fmt_bad = Some(v.to_string()),
                                }
                            }
                            p.tokens.push((Tk::Fmt, raw));
                            continue;
                        }
                        "in" | "tool" | "scope" => {
                            if !v.is_empty() {
                                p.scope = Some((v.to_string(), false));
                            }
                            p.tokens.push((Tk::Scope, raw));
                            continue;
                        }
                        _ if implicit && i == 0 && p.scope.is_none() => {
                            p.scope = Some((k.to_string(), true));
                            p.tokens.push((Tk::Scope, format!("{k}:")));
                            if !v.is_empty() {
                                add_word(&mut p, v, false);
                                p.tokens.push((Tk::Word, v.to_string()));
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
            }
        }
        add_word(&mut p, &body, neg);
        p.tokens.push((Tk::Word, raw));
    }
    p
}

/// Run a parsed query. `keep(doc_idx)` restricts the candidate docs (scope); with `browse` and no
/// positive words, every kept doc is returned (so `tool:` alone lists a tool's documents).
pub fn query(
    ix: &Index,
    docs: &[Doc],
    p: &Parsed,
    keep: &dyn Fn(usize) -> bool,
    browse: bool,
    limit: usize,
) -> Vec<Hit> {
    let toks = p.positives();
    if toks.is_empty() && !browse {
        return Vec::new();
    }
    let phrase = p.terms.join(" ");
    let mut scored: Vec<(i64, usize)> = Vec::new();
    for (ei, e) in ix.entries.iter().enumerate() {
        if !keep(e.idx) {
            continue;
        }
        if let Some(f) = p.fmt {
            if docs.get(e.idx).map(|d| d.format) != Some(f) {
                continue;
            }
        }
        if p.exclude.iter().any(|x| {
            e.label_l.contains(x.as_str())
                || e.desc_l.contains(x.as_str())
                || e.text_l.contains(x.as_str())
        }) {
            continue;
        }
        let mut score = 0i64;
        let mut ok = true;
        for t in &toks {
            let in_label = e.label_l.contains(t.as_str());
            let in_desc = e.desc_l.contains(t.as_str());
            let cnt = e.text_l.matches(t.as_str()).count();
            if !in_label && !in_desc && cnt == 0 {
                ok = false;
                break;
            }
            if in_label {
                score += 60;
                if e.label_l.starts_with(t.as_str()) || e.label_l.contains(&format!("/{t}")) {
                    score += 40;
                }
            }
            if in_desc {
                score += 25;
            }
            score += (cnt.min(30) * 2) as i64;
        }
        if !ok {
            continue;
        }
        if p.terms.len() > 1 && e.text_l.contains(&phrase) {
            score += 30;
        }
        scored.push((score - (e.label_l.len() as i64) / 8, ei));
    }
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| ix.entries[a.1].label_l.cmp(&ix.entries[b.1].label_l))
    });
    let re = token_regex(&toks);
    scored
        .into_iter()
        .take(limit)
        .map(|(score, ei)| {
            let e = &ix.entries[ei];
            let md = docs
                .get(e.idx)
                .is_some_and(|d| d.format == Format::Markdown);
            let sn = re
                .as_ref()
                .map(|r| snippet(&e.text, r, md))
                .unwrap_or_default();
            Hit {
                idx: e.idx,
                score,
                snippet: sn,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn doc(rel: &str) -> Doc {
        index::make_doc(Path::new("/r"), &PathBuf::from(format!("/r/{rel}"))).unwrap()
    }

    fn ix(texts: &[(&str, &str)]) -> (Vec<Doc>, Index) {
        let docs: Vec<Doc> = texts.iter().map(|(p, _)| doc(p)).collect();
        let entries = texts
            .iter()
            .enumerate()
            .map(|(i, (_, t))| Entry {
                idx: i,
                label_l: docs[i].label.to_lowercase(),
                desc_l: String::new(),
                text: t.to_string(),
                text_l: t.to_lowercase(),
            })
            .collect();
        (docs, Index { entries })
    }

    fn run(ix: &Index, docs: &[Doc], q: &str) -> Vec<String> {
        let p = parse(q);
        query(ix, docs, &p, &|_| true, p.fmt.is_some(), 20)
            .iter()
            .map(|h| docs[h.idx].label.clone())
            .collect()
    }

    #[test]
    fn and_semantics_ranking_and_snippets() {
        let (docs, ix) = ix(&[
            (
                "hub/api.md",
                "# API\n\nThe zebra endpoint sends notifications to every client.",
            ),
            (
                "hub/arch.md",
                "# Architecture\n\nDeduplication window and zebra handling. Notifications too.",
            ),
            ("other/zebra.md", "unrelated"),
            ("misc.md", "nothing here"),
        ]);
        let labels = run(&ix, &docs, "zebra notifications");
        assert_eq!(labels.len(), 2, "{labels:?}");
        assert!(
            labels.contains(&"hub/api".to_string()) && labels.contains(&"hub/arch".to_string())
        );
        assert_eq!(
            run(&ix, &docs, "zebra")[0],
            "other/zebra",
            "label hit ranks first"
        );
        assert!(run(&ix, &docs, "nomatchword").is_empty());
        let p = parse("zebra");
        let h = query(&ix, &docs, &p, &|_| true, false, 10);
        let hit = h.iter().find(|x| docs[x.idx].label == "hub/api").unwrap();
        assert!(
            hit.snippet.contains("<mark>zebra</mark>"),
            "{}",
            hit.snippet
        );
    }

    #[test]
    fn parses_scope_filters_phrases_and_exclusions() {
        let p = parse("mpdpop:fade lines");
        assert_eq!(p.scope, Some(("mpdpop".into(), true)));
        assert_eq!(p.terms, vec!["fade", "lines"]);
        assert_eq!(p.without(Tk::Scope), "fade lines");

        let p = parse("mpdpop:");
        assert_eq!(p.scope, Some(("mpdpop".into(), true)));
        assert!(p.terms.is_empty());

        let p = parse(r#"in:tool/usage fmt:MD "exact phrase" !draft word"#);
        assert_eq!(p.scope, Some(("tool/usage".into(), false)));
        assert_eq!(p.fmt, Some(Format::Markdown));
        assert_eq!(p.phrases, vec!["exact phrase"]);
        assert_eq!(p.exclude, vec!["draft"]);
        assert_eq!(p.terms, vec!["word"]);
        assert_eq!(
            p.without(Tk::Fmt),
            r#"in:tool/usage "exact phrase" !draft word"#
        );

        // shorthand only on the first word; URLs/times fall back to plain words when unresolved
        let p = parse("word mpdpop:fade");
        assert_eq!(p.scope, None);
        assert_eq!(p.terms, vec!["word", "mpdpop:fade"]);
        assert_eq!(
            parse_with("http://x.y/z", false).terms,
            vec!["http://x.y/z"]
        );
        // flags stay literal: a leading dash is not an exclusion
        assert_eq!(parse("--add -pipe").terms, vec!["--add", "-pipe"]);
        assert_eq!(parse("fmt:nope x").fmt_bad.as_deref(), Some("nope"));
        assert_eq!(
            parse("\"unterminated phrase").phrases,
            vec!["unterminated phrase"]
        );
    }

    #[test]
    fn phrases_exclusions_formats_and_scope_filter() {
        let (docs, ix) = ix(&[
            ("a/one.md", "the quick brown fox draft"),
            ("a/two.md", "quick and brown but not together"),
            ("b/three.txt", "the quick brown fox final"),
        ]);
        assert_eq!(run(&ix, &docs, r#""quick brown""#).len(), 2);
        assert_eq!(run(&ix, &docs, r#""quick brown" !draft"#), vec!["b/three"]);
        assert_eq!(run(&ix, &docs, "fmt:text quick"), vec!["b/three"]);
        assert_eq!(
            run(&ix, &docs, "fmt:md"),
            vec!["a/one", "a/two"],
            "format alone browses"
        );
        let p = parse("quick");
        let only_b = |i: usize| docs[i].label.starts_with("b/");
        let h = query(&ix, &docs, &p, &only_b, false, 10);
        assert_eq!(h.len(), 1);
        assert_eq!(docs[h[0].idx].label, "b/three");
        let browse = query(&ix, &docs, &parse(""), &only_b, true, 10);
        assert_eq!(browse.len(), 1);
        assert!(query(&ix, &docs, &parse(""), &only_b, false, 10).is_empty());
    }

    #[test]
    fn markdown_links_are_flattened_in_snippets() {
        let re = token_regex(&["window".to_string()]).unwrap();
        let s = snippet(
            "Deduplication window explained in [api](api.md) and `code`.",
            &re,
            true,
        );
        assert!(
            s.contains("<mark>window</mark> explained in api and code."),
            "{s}"
        );
    }

    #[test]
    fn snippet_escapes_html() {
        let re = token_regex(&["x".to_string()]).unwrap();
        let s = snippet("a <script>x</script> b", &re, false);
        assert!(
            s.contains("&lt;script&gt;<mark>x</mark>&lt;/script&gt;"),
            "{s}"
        );
    }
}
