//! Scanning the doc folders, classifying files, name matching and descriptions.

use crate::render::roff;
use regex::Regex;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Man,
    Markdown,
    Html,
    Text,
    Help,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::Man => "man",
            Format::Markdown => "md",
            Format::Html => "html",
            Format::Text => "text",
            Format::Help => "help",
        }
    }
    pub fn parse(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "man" | "roff" | "mdoc" | "nroff" => Some(Format::Man),
            "md" | "markdown" => Some(Format::Markdown),
            "html" | "htm" => Some(Format::Html),
            "text" | "txt" | "plain" => Some(Format::Text),
            "help" => Some(Format::Help),
            _ => None,
        }
    }
    pub fn rank(self) -> u8 {
        match self {
            Format::Man => 0,
            Format::Markdown => 1,
            Format::Html => 2,
            Format::Help => 3,
            Format::Text => 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub path: PathBuf,
    pub root: PathBuf,
    pub stem: String,
    pub section: Option<String>,
    pub format: Format,
    pub gz: bool,
    pub ancestors: Vec<String>,
    /// Unique, human-facing name: `tool`, `tool/topic`, `tool/sub/topic` (README collapses to its folder).
    pub label: String,
    /// Lower-case relative path without extension, `/`-separated (for `tool docs/readme` lookups).
    pub rel: String,
}

const MD: &[&str] = &["md", "markdown", "mdown", "mkd"];
const HTML: &[&str] = &["html", "htm", "xhtml"];
const TEXT: &[&str] = &["txt", "text", "rst", "adoc", "asciidoc", "org", "pod"];
const ROFF: &[&str] = &["man", "roff", "nroff", "mdoc"];
const GENERIC: &[&str] = &[
    "readme",
    "index",
    "usage",
    "help",
    "manual",
    "man",
    "doc",
    "docs",
    "changelog",
    "license",
];

pub fn is_section(s: &str) -> bool {
    let mut c = s.chars();
    match c.next() {
        Some('1'..='9') => {}
        _ => return false,
    }
    let rest: Vec<char> = c.collect();
    rest.len() <= 3 && rest.iter().all(|ch| ch.is_ascii_lowercase())
}

pub fn is_generic_name(stem: &str) -> bool {
    GENERIC.contains(&stem.to_ascii_lowercase().as_str())
}

/// (stem, section, format, gzipped) — or None if the file is not a doc we understand.
pub fn classify(path: &Path) -> Option<(String, Option<String>, Format, bool)> {
    let name = path.file_name()?.to_string_lossy().to_string();
    if name.starts_with('.') {
        return None;
    }
    let (base, gz) = match name
        .strip_suffix(".gz")
        .or_else(|| name.strip_suffix(".GZ"))
    {
        Some(b) => (b.to_string(), true),
        None => (name.clone(), false),
    };
    let split_sec = |stem: &str| -> (String, Option<String>) {
        match stem.rsplit_once('.') {
            Some((s, e)) if is_section(e) && !s.is_empty() => (s.to_string(), Some(e.to_string())),
            _ => (stem.to_string(), None),
        }
    };
    match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => {
            let ext_l = ext.to_ascii_lowercase();
            let fmt = if MD.contains(&ext_l.as_str()) {
                Format::Markdown
            } else if HTML.contains(&ext_l.as_str()) {
                Format::Html
            } else if TEXT.contains(&ext_l.as_str()) {
                Format::Text
            } else if ROFF.contains(&ext_l.as_str()) {
                Format::Man
            } else if ext_l == "help" {
                Format::Help
            } else if is_section(&ext_l) {
                return Some((stem.to_string(), Some(ext_l), Format::Man, gz));
            } else {
                return None;
            };
            let (stem, sec) = split_sec(stem);
            Some((stem, sec, fmt, gz))
        }
        _ => {
            if base.is_empty() {
                None
            } else {
                Some((base, None, Format::Text, gz))
            }
        }
    }
}

fn section_from_dir(name: &str) -> Option<String> {
    let l = name.to_ascii_lowercase();
    let rest = l.strip_prefix("man").or_else(|| l.strip_prefix("cat"))?;
    if is_section(rest) {
        Some(rest.to_string())
    } else {
        None
    }
}

/// Build a `Doc` for `path` found under `root` (None if it is not a doc file).
pub fn make_doc(root: &Path, path: &Path) -> Option<Doc> {
    let (stem0, mut section, format, gz) = classify(path)?;
    let rel_path = path.strip_prefix(root).unwrap_or(path);
    let mut ancestors: Vec<String> = Vec::new();
    let mut comps: Vec<String> = Vec::new();
    if let Some(parent) = rel_path.parent() {
        for c in parent.components() {
            let n = c.as_os_str().to_string_lossy().to_string();
            let sec = section_from_dir(&n);
            if section.is_none() {
                section = sec.clone();
            }
            ancestors.push(n.to_ascii_lowercase());
            if sec.is_none() {
                comps.push(n);
            }
        }
    }
    let low = stem0.to_ascii_lowercase();
    let mut label_parts = comps.clone();
    if !((low == "readme" || low == "index") && !comps.is_empty()) {
        label_parts.push(stem0);
    }
    let mut rel_parts: Vec<String> = comps.iter().map(|c| c.to_ascii_lowercase()).collect();
    rel_parts.push(low.clone());
    Some(Doc {
        path: path.to_path_buf(),
        root: root.to_path_buf(),
        stem: low,
        section,
        format,
        gz,
        ancestors,
        label: label_parts.join("/"),
        rel: rel_parts.join("/"),
    })
}

pub fn scan(roots: &[PathBuf]) -> Vec<Doc> {
    let mut docs = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let walker = WalkDir::new(root)
            .follow_links(true)
            .max_depth(8)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                let n = e.file_name().to_string_lossy();
                !(n.starts_with('.') || n == "node_modules" || n == "target")
            });
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            if entry
                .metadata()
                .map(|m| m.len() > 32 * 1024 * 1024)
                .unwrap_or(false)
            {
                continue;
            }
            if let Some(d) = make_doc(root, entry.path()) {
                docs.push(d);
            }
        }
    }
    docs
}

pub fn norm_name(name: &str) -> String {
    let l = name.trim().to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(s) = l.strip_suffix(ext) {
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    l
}

/// Docs matching `name` (file stem, or any ancestor folder name), best first.
pub fn find<'a>(docs: &'a [Doc], name: &str, section: Option<&str>) -> Vec<&'a Doc> {
    let n = norm_name(name);
    let root_idx = |d: &Doc| -> usize { d.root.as_os_str().len() };
    let mut hits: Vec<(u8, &Doc)> = Vec::new();
    for d in docs {
        if let Some(sec) = section {
            match d.section.as_deref() {
                Some(s) if s == sec || s.starts_with(sec) => {}
                _ => continue,
            }
        }
        let kind = if d.stem == n {
            0
        } else if d.ancestors.contains(&n) {
            1
        } else {
            continue;
        };
        hits.push((kind, d));
    }
    hits.sort_by(|(ka, a), (kb, b)| {
        let key = |k: &u8, d: &Doc| {
            (
                *k,
                d.format.rank(),
                if *k == 1 {
                    u8::from(!is_generic_name(&d.stem))
                } else {
                    0
                },
                d.section.clone().unwrap_or_default(),
                root_idx(d),
                d.path.clone(),
            )
        };
        key(ka, a).cmp(&key(kb, b))
    });
    hits.into_iter().map(|(_, d)| d).collect()
}

/// The tool a doc belongs to: first path segment of its label (`mpd-lyrics/USAGE` -> `mpd-lyrics`).
pub fn tool_key(d: &Doc) -> String {
    d.label.split('/').next().unwrap_or(&d.label).to_string()
}

pub fn display_name(d: &Doc) -> String {
    tool_key(d)
}

pub fn decode_text(bytes: &[u8]) -> Result<String, String> {
    let s = if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        char::decode_utf16(units)
            .map(|r| r.unwrap_or('\u{fffd}'))
            .collect::<String>()
    } else {
        if bytes.iter().take(8192).any(|b| *b == 0) {
            return Err("looks like a binary file".to_string());
        }
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(b).into_owned()
    };
    Ok(strip_overstrike(&s.replace("\r\n", "\n")))
}

/// Remove nroff-style overstrike (`X\bX` bold, `_\bX` underline).
fn strip_overstrike(s: &str) -> String {
    if !s.contains('\u{8}') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '\u{8}' {
            out.pop();
        } else {
            out.push(c);
        }
    }
    out
}

pub fn read_file(path: &Path, gz: bool) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bytes = if gz || bytes.starts_with(&[0x1f, 0x8b]) {
        let mut d = flate2::read::GzDecoder::new(&bytes[..]);
        let mut v = Vec::new();
        d.read_to_end(&mut v)
            .map_err(|e| format!("{}: gzip: {e}", path.display()))?;
        v
    } else {
        bytes
    };
    decode_text(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Load a doc, following roff `.so` alias pages.
pub fn load(doc: &Doc) -> Result<String, String> {
    let mut text = read_file(&doc.path, doc.gz)?;
    for _ in 0..3 {
        let t = text.trim();
        if !(t.starts_with(".so ") && t.lines().count() <= 2) {
            break;
        }
        let target = t[4..].lines().next().unwrap_or("").trim().to_string();
        let mut cands: Vec<PathBuf> = vec![doc.root.join(&target)];
        if let Some(p) = doc.path.parent() {
            cands.push(p.join(&target));
            if let Some(b) = Path::new(&target).file_name() {
                cands.push(p.join(b));
            }
        }
        let mut next = None;
        'outer: for c in cands {
            for cand in [c.clone(), PathBuf::from(format!("{}.gz", c.display()))] {
                if cand.is_file() {
                    next = read_file(&cand, cand.extension().is_some_and(|e| e == "gz")).ok();
                    break 'outer;
                }
            }
        }
        match next {
            Some(n) => text = n,
            None => break,
        }
    }
    Ok(text)
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n {
        let t: String = s.chars().take(n - 1).collect();
        format!("{t}…")
    } else {
        s
    }
}

fn md_clean(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("valid regex"));
    let t = re.replace_all(s, "$1");
    let t = t.replace(['`', '*'], "").replace("__", "");
    let t = t.trim().trim_start_matches(['>', '#', ' ']);
    t.strip_prefix("- ").unwrap_or(t).trim().to_string()
}

fn describe_markdown(head: &str) -> Option<String> {
    let mut heading: Option<String> = None;
    let mut para = String::new();
    let mut in_fence = false;
    let mut in_fm = head.starts_with("---\n");
    for (i, l) in head.lines().enumerate() {
        let t = l.trim();
        if in_fm {
            if i > 0 && t == "---" {
                in_fm = false;
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            if !para.is_empty() {
                break;
            }
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if t.is_empty() {
            if para.is_empty() {
                continue;
            }
            break;
        }
        if t.starts_with('<')
            || t.starts_with("![")
            || t.starts_with("[![")
            || t.starts_with('|')
            || t.starts_with("---")
            || t.starts_with("===")
        {
            continue;
        }
        if let Some(h) = t.strip_prefix('#') {
            if heading.is_none() {
                heading = Some(md_clean(h.trim_start_matches('#')));
            }
            if !para.is_empty() {
                break;
            }
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(t);
    }
    let p = md_clean(&para);
    if p.chars().count() >= 25 && !p.ends_with(':') {
        return Some(p);
    }
    match heading.filter(|h| !h.is_empty()) {
        Some(h) if p.is_empty() || p.ends_with(':') => Some(h),
        Some(h) => Some(format!("{h} — {p}")),
        None => Some(p),
    }
}

fn describe_uncached(doc: &Doc) -> String {
    let Ok(text) = load(doc) else {
        return String::new();
    };
    let head: String = text.chars().take(16 * 1024).collect();
    let d = match doc.format {
        Format::Man => roff::name_line(&head).map(|l| match l.split_once(" - ") {
            Some((_, d)) => d.to_string(),
            None => l,
        }),
        Format::Markdown => describe_markdown(&head),
        Format::Html => crate::render::html::title_of(&head),
        Format::Help | Format::Text => head
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty() && !l.chars().all(|c| c == '=' || c == '-' || c == '#'))
            .map(|s| s.to_string()),
    };
    clip(&d.unwrap_or_default(), 72)
}

/// One-line description for listings/apropos (cached on disk by path + mtime + size).
pub fn describe(doc: &Doc) -> String {
    if let Some(d) = crate::cache::lookup(&doc.path) {
        return d;
    }
    let d = describe_uncached(doc);
    crate::cache::put(&doc.path, &d);
    d
}

fn lev(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

pub fn suggest(docs: &[Doc], name: &str) -> Vec<String> {
    let n = norm_name(name);
    let mut names: Vec<String> = docs
        .iter()
        .map(|d| tool_key(d).to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    let mut scored: Vec<(usize, String)> = names
        .into_iter()
        .filter_map(|c| {
            let d = lev(&c, &n);
            let sub = n.len() >= 3 && (c.contains(&n) || n.contains(&c));
            if sub || (n.len() >= 4 && d <= 2) || d <= 1 {
                Some((if sub { 0 } else { d }, c))
            } else {
                None
            }
        })
        .collect();
    scored.sort();
    scored.into_iter().take(5).map(|(_, c)| c).collect()
}

/// Docs whose name, folder or description contains `kw`.
pub fn search<'a>(docs: &'a [Doc], kw: &str) -> Vec<&'a Doc> {
    let k = kw.to_ascii_lowercase();
    let mut out: Vec<&Doc> = docs
        .iter()
        .filter(|d| {
            d.stem.contains(&k)
                || d.ancestors.iter().any(|a| a.contains(&k))
                || describe(d).to_ascii_lowercase().contains(&k)
        })
        .collect();
    out.sort_by_key(|d| (display_name(d), d.format.rank(), d.path.clone()));
    out
}

/// File stem as written on disk (original case), used as a topic name.
pub fn topic_label(d: &Doc) -> String {
    classify(&d.path)
        .map(|c| c.0)
        .unwrap_or_else(|| d.stem.clone())
}

pub enum Topic<'a> {
    Found(Vec<&'a Doc>),
    Ambiguous(Vec<&'a Doc>),
    NotFound,
}

/// Pick docs among `hits` (all docs matching a tool name) by topic: exact stem, else a unique
/// prefix, else a unique substring.
pub fn topic<'a>(hits: &[&'a Doc], t: &str) -> Topic<'a> {
    let n = norm_name(t).replace('\\', "/");
    let n = n.trim_matches('/').to_string();
    let pick = |f: &dyn Fn(&Doc) -> bool| -> Vec<&'a Doc> {
        hits.iter().copied().filter(|d| f(d)).collect()
    };
    let suffix = format!("/{n}");
    let exact = pick(&|d| d.stem == n || d.rel == n || d.rel.ends_with(&suffix));
    if !exact.is_empty() {
        return Topic::Found(exact);
    }
    let pre = |d: &Doc| d.stem.starts_with(&n) || d.rel.contains(&format!("/{n}"));
    let sub = |d: &Doc| d.stem.contains(&n) || d.rel.contains(&n);
    for f in [&pre as &dyn Fn(&Doc) -> bool, &sub] {
        let m = pick(f);
        let mut stems: Vec<&str> = m.iter().map(|d| d.rel.as_str()).collect();
        stems.sort();
        stems.dedup();
        match stems.len() {
            0 => continue,
            1 => return Topic::Found(m),
            _ => return Topic::Ambiguous(m),
        }
    }
    Topic::NotFound
}

/// Distinct topic names (label below the tool folder; the README is `README`), in rank order.
pub fn topic_names(hits: &[&Doc]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for d in hits {
        let key = tool_key(d);
        let l = match d.label.strip_prefix(&format!("{key}/")) {
            Some(rest) => rest.to_string(),
            None if is_generic_name(&d.stem) => "README".to_string(),
            None => topic_label(d),
        };
        if !v.iter().any(|x| x.eq_ignore_ascii_case(&l)) {
            v.push(l);
        }
    }
    v
}

pub struct ToolInfo<'a> {
    pub key: String,
    pub count: usize,
    pub best: &'a Doc,
}

fn best_rank(d: &Doc) -> (u8, u8, String) {
    (
        d.format.rank(),
        u8::from(!is_generic_name(&d.stem)),
        d.path.to_string_lossy().to_string(),
    )
}

/// One entry per tool (first label segment), with doc count and the best doc, sorted by name.
pub fn tools(docs: &[Doc]) -> Vec<ToolInfo<'_>> {
    let mut map: std::collections::BTreeMap<String, ToolInfo<'_>> =
        std::collections::BTreeMap::new();
    for d in docs {
        let key = tool_key(d);
        let e = map.entry(key.to_ascii_lowercase()).or_insert(ToolInfo {
            key: key.clone(),
            count: 0,
            best: d,
        });
        e.count += 1;
        if best_rank(d) < best_rank(e.best) {
            e.best = d;
            e.key = key;
        }
    }
    map.into_values().collect()
}

/// Tool names that start with `prefix` (case-insensitive), for unique-prefix lookup.
pub fn prefix_tools(docs: &[Doc], prefix: &str) -> Vec<String> {
    let p = norm_name(prefix);
    if p.chars().count() < 2 {
        return Vec::new();
    }
    tools(docs)
        .into_iter()
        .map(|t| t.key)
        .filter(|k| k.to_ascii_lowercase().starts_with(&p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(n: &str) -> Option<(String, Option<String>, Format, bool)> {
        classify(Path::new(n))
    }

    fn mk(p: &str) -> Doc {
        make_doc(Path::new("/r"), &PathBuf::from(format!("/r/{p}"))).unwrap()
    }

    #[test]
    fn classify_names() {
        assert_eq!(
            c("git.1"),
            Some(("git".into(), Some("1".into()), Format::Man, false))
        );
        assert_eq!(
            c("git-commit.1.gz"),
            Some(("git-commit".into(), Some("1".into()), Format::Man, true))
        );
        assert_eq!(
            c("tool.md"),
            Some(("tool".into(), None, Format::Markdown, false))
        );
        assert_eq!(
            c("tool.1.md"),
            Some(("tool".into(), Some("1".into()), Format::Markdown, false))
        );
        assert_eq!(c("README.MD").unwrap().2, Format::Markdown);
        assert_eq!(c("a.html").unwrap().2, Format::Html);
        assert_eq!(c("a.txt").unwrap().2, Format::Text);
        assert_eq!(c("a.help").unwrap().2, Format::Help);
        assert_eq!(c("LICENSE").unwrap().2, Format::Text);
        assert_eq!(c("image.png"), None);
        assert_eq!(c("tool.exe"), None);
        assert_eq!(c(".hidden.md"), None);
        assert_eq!(c("python3.11"), None);
    }

    #[test]
    fn labels_are_unique_and_keep_generic_names() {
        assert_eq!(mk("mpd-lyrics/README.md").label, "mpd-lyrics");
        assert_eq!(mk("mpd-lyrics/USAGE.md").label, "mpd-lyrics/USAGE");
        assert_eq!(mk("mpd-lyrics/docs/README.md").label, "mpd-lyrics/docs");
        assert_eq!(mk("mpd-lyrics/docs/API.md").label, "mpd-lyrics/docs/API");
        assert_eq!(mk("man1/git.1").label, "git");
        assert_eq!(mk("foo.md").label, "foo");
        assert_eq!(tool_key(&mk("mpd-lyrics/docs/API.md")), "mpd-lyrics");
        assert_eq!(mk("mpd-lyrics/docs/API.md").rel, "mpd-lyrics/docs/api");
    }

    #[test]
    fn matching_and_rank() {
        let docs = vec![
            mk("mytool/README.md"),
            mk("mytool/notes.txt"),
            mk("mytool.1"),
            mk("other.md"),
            mk("mytool.md"),
        ];
        let hits = find(&docs, "MyTool", None);
        let names: Vec<String> = hits
            .iter()
            .map(|d| d.path.strip_prefix("/r").unwrap().display().to_string())
            .collect();
        assert_eq!(
            names,
            vec![
                "mytool.1",
                "mytool.md",
                "mytool/README.md",
                "mytool/notes.txt"
            ]
        );
        assert!(find(&docs, "mytool.exe", None).len() == 4);
        assert_eq!(find(&docs, "mytool", Some("1")).len(), 1);
        assert!(find(&docs, "nothing", None).is_empty());
    }

    #[test]
    fn suggestions_and_prefixes() {
        let docs = vec![
            mk("pipinfo.md"),
            mk("battmon.md"),
            mk("zzzz.md"),
            mk("mpd-lyrics/README.md"),
            mk("mpd-lyrics/USAGE.md"),
        ];
        assert_eq!(suggest(&docs, "pipinf"), vec!["pipinfo"]);
        assert_eq!(suggest(&docs, "batmon"), vec!["battmon"]);
        assert_eq!(prefix_tools(&docs, "mpd"), vec!["mpd-lyrics"]);
        assert!(prefix_tools(&docs, "m").is_empty());
        let t = tools(&docs);
        assert_eq!(t.len(), 4);
        let m = t.iter().find(|x| x.key == "mpd-lyrics").unwrap();
        assert_eq!(m.count, 2);
        assert_eq!(m.best.stem, "readme");
    }

    #[test]
    fn decode_variants() {
        assert_eq!(decode_text(b"a\r\nb").unwrap(), "a\nb");
        let mut u16le = vec![0xFF, 0xFE];
        for u in "hi".encode_utf16() {
            u16le.extend(u.to_le_bytes());
        }
        assert_eq!(decode_text(&u16le).unwrap(), "hi");
        assert!(decode_text(&[0, 1, 2]).is_err());
        assert_eq!(decode_text(b"N\x08NAME").unwrap(), "NAME");
    }

    #[test]
    fn topics() {
        let docs = [
            mk("hub/README.md"),
            mk("hub/api.md"),
            mk("hub/architecture.md"),
            mk("hub/gntp-protocol.md"),
            mk("hub/docs/README.md"),
        ];
        let hits: Vec<&Doc> = docs.iter().collect();
        assert!(
            matches!(topic(&hits, "API"), Topic::Found(v) if v.len() == 1 && v[0].stem == "api")
        );
        assert!(matches!(topic(&hits, "arch"), Topic::Found(v) if v[0].stem == "architecture"));
        assert!(
            matches!(topic(&hits, "protocol"), Topic::Found(v) if v[0].stem == "gntp-protocol")
        );
        assert!(matches!(topic(&hits, "a"), Topic::Ambiguous(_)));
        assert!(matches!(topic(&hits, "zzz"), Topic::NotFound));
        assert!(
            matches!(topic(&hits, "docs/readme"), Topic::Found(v) if v.len() == 1 && v[0].rel == "hub/docs/readme")
        );
        assert_eq!(
            topic_names(&hits),
            vec!["README", "api", "architecture", "gntp-protocol", "docs"]
        );
    }

    #[test]
    fn markdown_descriptions() {
        let d = describe_markdown("# T\n\nStart with:\n\n```\ncode\n```\n").unwrap();
        assert_eq!(d, "T");
        let d = describe_markdown(
            "# Integrations\n\n`-pipe` turns mpd-lyrics into a headless source of lines.\n",
        )
        .unwrap();
        assert_eq!(d, "-pipe turns mpd-lyrics into a headless source of lines.");
        let d = describe_markdown("[![ci](x)](y)\n\n# Tool\n\nSynchronised lyrics for [MPD](https://x.org) in your terminal.\n").unwrap();
        assert_eq!(d, "Synchronised lyrics for MPD in your terminal.");
    }
}
