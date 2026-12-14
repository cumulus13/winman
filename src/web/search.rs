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

fn tokens(q: &str) -> Vec<String> {
    q.split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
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

pub fn query(ix: &Index, docs: &[Doc], q: &str, limit: usize) -> Vec<Hit> {
    let toks = tokens(q);
    if toks.is_empty() {
        return Vec::new();
    }
    let phrase = toks.join(" ");
    let mut scored: Vec<(i64, usize)> = Vec::new();
    for (ei, e) in ix.entries.iter().enumerate() {
        let mut score = 0i64;
        let mut ok = true;
        for t in &toks {
            let in_label = e.label_l.contains(t.as_str());
            let in_desc = e.desc_l.contains(t.as_str());
            let cnt = if in_label || in_desc {
                0
            } else {
                e.text_l.matches(t.as_str()).count()
            };
            let cnt_any = if cnt > 0 {
                cnt
            } else {
                usize::from(e.text_l.contains(t.as_str()))
            };
            if !in_label && !in_desc && cnt_any == 0 {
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
            score += (e.text_l.matches(t.as_str()).count().min(30) * 2) as i64;
        }
        if !ok {
            continue;
        }
        if toks.len() > 1 && e.text_l.contains(&phrase) {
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
        let h = query(&ix, &docs, "zebra notifications", 10);
        let labels: Vec<&str> = h.iter().map(|x| docs[x.idx].label.as_str()).collect();
        assert_eq!(labels.len(), 2, "{labels:?}");
        assert!(labels.contains(&"hub/api") && labels.contains(&"hub/arch"));
        let h = query(&ix, &docs, "zebra", 10);
        assert_eq!(docs[h[0].idx].label, "other/zebra", "label hit ranks first");
        assert!(query(&ix, &docs, "nomatchword", 10).is_empty());
        let hit = h.iter().find(|x| docs[x.idx].label == "hub/api").unwrap();
        assert!(
            hit.snippet.contains("<mark>zebra</mark>"),
            "{}",
            hit.snippet
        );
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
