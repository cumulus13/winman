//! `man --web`: a local documentation website (axum + tokio).
//!
//! Server-rendered pages (no build step), light/dark theme, live search, TOC, mermaid diagrams,
//! syntax highlighting, man pages / Markdown / HTML / text docs from the same folders as the CLI.

mod lines;
mod md;
mod sanitize;
mod search;

use crate::index::{self, Doc, Format};
use crate::render::html::escape;
use crate::render::theme::{self, Theme};
use crate::render::{highlight, plain, roff};
use axum::body::Body;
use axum::extract::{Path as AxPath, Request, State};
use axum::http::{header, HeaderName, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

const CSS: &str = include_str!("assets/app.css");
const JS: &str = include_str!("assets/app.js");
const THEME_JS: &str = include_str!("assets/theme.js");
const FAVICON: &str = include_str!("assets/favicon.svg");
const MERMAID_GZ: &[u8] = include_bytes!("assets/mermaid.min.js.gz");

pub struct Options {
    pub host: String,
    pub port: u16,
    pub open: bool,
    pub roots: Vec<PathBuf>,
    /// CLI arguments (`TOOL [TOPIC]`) to open directly; empty = home page.
    pub target: Vec<String>,
}

// ---------------------------------------------------------------- state

struct Tool {
    key: String,
    docs: Vec<usize>,
}

struct Snapshot {
    docs: Vec<Doc>,
    mtime: Vec<u64>,
    root_idx: Vec<usize>,
    slug: Vec<String>,
    by_slug: HashMap<String, usize>,
    by_rel: HashMap<(usize, String), usize>,
    tools: Vec<Tool>,
    tool_idx: HashMap<String, usize>,
    doc_tool: Vec<usize>,
    stamp: u64,
    search: OnceLock<Arc<search::Index>>,
}

struct App {
    roots: Vec<PathBuf>,
    snap: RwLock<Arc<Snapshot>>,
    last: Mutex<Instant>,
    theme: Theme,
    css: String,
    syntax_css: String,
    loopback: bool,
    hosts: Vec<String>,
}

fn stamp_of(docs: &[Doc]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for d in docs {
        d.path.hash(&mut h);
        crate::cache::stamp(&d.path).hash(&mut h);
    }
    docs.len().hash(&mut h);
    h.finish()
}

fn rel_key(d: &Doc) -> String {
    d.path
        .strip_prefix(&d.root)
        .unwrap_or(&d.path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect::<Vec<_>>()
        .join("/")
}

fn build_snapshot(roots: &[PathBuf], mut docs: Vec<Doc>, stamp: u64) -> Snapshot {
    docs.sort_by_key(|d| {
        let key = index::tool_key(d);
        // top-level files first, then one group per sub-folder; the tool's own README leads
        let grp = d
            .label
            .strip_prefix(&format!("{key}/"))
            .and_then(|r| r.rsplit_once('/'))
            .map(|(g, _)| g.to_lowercase())
            .unwrap_or_default();
        let lead = u8::from(!(matches!(d.stem.as_str(), "readme" | "index") && d.label == key));
        (
            key.to_lowercase(),
            grp,
            lead,
            d.label.to_lowercase(),
            d.format.rank(),
            d.path.clone(),
        )
    });
    let mut slug: Vec<String> = Vec::with_capacity(docs.len());
    let mut by_slug: HashMap<String, usize> = HashMap::new();
    let mut by_rel = HashMap::new();
    let mut mtime = Vec::with_capacity(docs.len());
    let mut root_idx = Vec::with_capacity(docs.len());
    for (i, d) in docs.iter().enumerate() {
        let base = d.label.to_lowercase();
        let mut cand = base.clone();
        if by_slug.contains_key(&cand) {
            cand = format!("{base}.{}", d.format.label());
        }
        if by_slug.contains_key(&cand) {
            cand = format!(
                "{base}.{}.{}",
                d.format.label(),
                d.section.clone().unwrap_or_default()
            );
        }
        let mut n = 2;
        while by_slug.contains_key(&cand) {
            cand = format!("{base}.{n}");
            n += 1;
        }
        by_slug.insert(cand.clone(), i);
        slug.push(cand);
        let ri = roots.iter().position(|r| *r == d.root).unwrap_or(0);
        root_idx.push(ri);
        by_rel.entry((ri, rel_key(d))).or_insert(i);
        mtime.push(crate::cache::stamp(&d.path).0 / 1000);
    }
    let mut tools: Vec<Tool> = Vec::new();
    let mut tool_idx = HashMap::new();
    let mut doc_tool = Vec::with_capacity(docs.len());
    for (i, d) in docs.iter().enumerate() {
        let key = index::tool_key(d);
        let lk = key.to_lowercase();
        let ti = *tool_idx.entry(lk).or_insert_with(|| {
            tools.push(Tool {
                key,
                docs: Vec::new(),
            });
            tools.len() - 1
        });
        tools[ti].docs.push(i);
        doc_tool.push(ti);
    }
    Snapshot {
        docs,
        mtime,
        root_idx,
        slug,
        by_slug,
        by_rel,
        tools,
        tool_idx,
        doc_tool,
        stamp,
        search: OnceLock::new(),
    }
}

impl App {
    fn snapshot(&self) -> Arc<Snapshot> {
        let cur = self.snap.read().expect("snapshot lock").clone();
        {
            let mut last = self.last.lock().expect("last lock");
            if last.elapsed() < Duration::from_secs(2) {
                return cur;
            }
            *last = Instant::now();
        }
        let docs = index::scan(&self.roots);
        let stamp = stamp_of(&docs);
        if stamp == cur.stamp {
            return cur;
        }
        let new = Arc::new(build_snapshot(&self.roots, docs, stamp));
        *self.snap.write().expect("snapshot lock") = new.clone();
        new
    }
}

// ---------------------------------------------------------------- small helpers

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(uri: &Uri, key: &str) -> Option<String> {
    uri.query()?.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then(|| pct_decode(v))
    })
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn ymd(secs: u64) -> String {
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

fn resp(status: StatusCode, ctype: &str, body: impl Into<Body>) -> Response {
    let mut r = Response::new(body.into());
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(ctype).unwrap_or(HeaderValue::from_static("text/plain")),
    );
    r
}

fn html_resp(status: StatusCode, body: String) -> Response {
    let mut r = resp(status, "text/html; charset=utf-8", body);
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    r
}

fn json_resp(body: String) -> Response {
    let mut r = resp(StatusCode::OK, "application/json; charset=utf-8", body);
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    r
}

// ---------------------------------------------------------------- page template

#[derive(Default)]
struct Page {
    title: String,
    body: String,
    sidebar: String,
    toc: String,
    mermaid: bool,
    wide: bool,
    q: String,
    /// on document pages: the tool, offered as a "search only here" toggle
    scope_tool: Option<String>,
}

fn render_page(p: &Page) -> String {
    let side = if p.sidebar.is_empty() {
        String::new()
    } else {
        format!(
            "<nav class=\"sidebar\" aria-label=\"Documents\">{}</nav>",
            p.sidebar
        )
    };
    let toc = if p.toc.is_empty() {
        String::new()
    } else {
        format!(
            "<aside class=\"toc\" aria-label=\"On this page\">{}</aside>",
            p.toc
        )
    };
    let layout = if p.wide || (p.sidebar.is_empty() && p.toc.is_empty()) {
        "layout wide"
    } else {
        "layout"
    };
    let scopebtn = match &p.scope_tool {
        Some(t) => format!(
            "<button type=\"button\" id=\"scope\" class=\"scopebtn\" aria-pressed=\"false\" data-scope=\"{0}\" title=\"Search only in {0}\">in: {0}</button><input type=\"hidden\" name=\"in\" id=\"inscope\" value=\"{0}\" disabled>",
            escape(t)
        ),
        None => String::new(),
    };
    let mermaid = if p.mermaid {
        "<script src=\"/assets/mermaid.min.js\" defer></script>\n"
    } else {
        ""
    };
    format!(
        "<!doctype html>\n<html lang=\"en\" data-theme=\"light\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"author\" content=\"{author}\">\n<title>{title} · man</title>\n<script src=\"/assets/theme.js\"></script>\n<link rel=\"stylesheet\" href=\"/assets/app.css\">\n<link rel=\"stylesheet\" href=\"/assets/syntax.css\">\n<link rel=\"icon\" href=\"/assets/favicon.svg\" type=\"image/svg+xml\">\n</head>\n<body>\n<header class=\"topbar\">\n<button id=\"menu\" class=\"iconbtn\" type=\"button\" aria-label=\"Toggle navigation\">☰</button>\n<a class=\"brand\" href=\"/\"><b>man</b><span> web</span></a>\n<form class=\"search\" action=\"/search\" method=\"get\" role=\"search\">{scopebtn}<input id=\"q\" name=\"q\" type=\"search\" placeholder=\"Search all docs…\" autocomplete=\"off\" value=\"{q}\" aria-label=\"Search\"><kbd>/</kbd><div id=\"suggest\" class=\"suggest\" hidden></div></form>\n<button id=\"theme\" class=\"iconbtn\" type=\"button\" aria-label=\"Change theme\">◐</button>\n</header>\n<div class=\"{layout}\">\n{side}\n<main class=\"content\">\n{body}\n</main>\n{toc}\n</div>\n{footer}\n{mermaid}<script src=\"/assets/app.js\" defer></script>\n</body>\n</html>\n",
        title = escape(&p.title),
        footer = footer_html(),
        author = escape(crate::about::AUTHOR),
        q = escape(&p.q),
        scopebtn = scopebtn,
        body = p.body,
    )
}

fn footer_html() -> String {
    use crate::about::{AUTHOR, EMAIL, REPO};
    format!(
        "<footer class=\"sitefoot\"><span><b>man</b> web · winman {ver}</span><span class=\"dot\">·</span><span>Made by <a href=\"mailto:{email}\">{author}</a></span><span class=\"dot\">·</span><a href=\"mailto:{email}\">{email}</a><span class=\"dot\">·</span><a href=\"{repo}\" target=\"_blank\" rel=\"noopener noreferrer\">GitHub</a></footer>",
        ver = env!("CARGO_PKG_VERSION"),
        email = escape(EMAIL),
        author = escape(AUTHOR),
        repo = escape(REPO)
    )
}

fn not_found(msg: &str) -> Response {
    let body = format!("<div class=\"empty\"><h1>404</h1><p>{}</p><p><a class=\"btn\" href=\"/\">← All docs</a></p></div>", escape(msg));
    html_resp(
        StatusCode::NOT_FOUND,
        render_page(&Page {
            title: "Not found".into(),
            body,
            wide: true,
            ..Page::default()
        }),
    )
}

// ---------------------------------------------------------------- link resolution

fn has_scheme(u: &str) -> bool {
    match (u.find(':'), u.find('/')) {
        (Some(c), Some(s)) => c < s,
        (Some(_), None) => true,
        _ => false,
    }
}

const ASSET_EXT: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("bmp", "image/bmp"),
    ("avif", "image/avif"),
    ("pdf", "application/pdf"),
];

fn asset_type(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    ASSET_EXT.iter().find(|(e, _)| *e == ext).map(|(_, t)| *t)
}

/// Rewrite a relative link/image URL found in doc `idx`: other docs → `/d/slug`, assets → `/raw/…`.
fn resolve_url(
    snap: &Snapshot,
    roots: &[PathBuf],
    idx: usize,
    url: &str,
    _image: bool,
) -> Option<String> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('#') || url.starts_with("//") || has_scheme(url) {
        return None;
    }
    let (path_part, suffix) = match url.find(['#', '?']) {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, ""),
    };
    let path_part = pct_decode(&path_part.replace('+', "%2B"));
    let d = &snap.docs[idx];
    let ri = snap.root_idx[idx];
    let mut comps: Vec<String> = d
        .path
        .strip_prefix(&d.root)
        .ok()?
        .parent()
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    for seg in path_part.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                comps.pop()?;
            }
            s => comps.push(s.to_string()),
        }
    }
    if comps.is_empty() {
        return None;
    }
    let joined = comps.join("/");
    if let Some(&t) = snap.by_rel.get(&(ri, joined.to_lowercase())) {
        return Some(format!("/d/{}{suffix}", enc(&snap.slug[t])));
    }
    if asset_type(&joined).is_some() {
        let full = roots.get(ri)?.join(&joined);
        if full.is_file() {
            return Some(format!("/raw/{ri}/{}{suffix}", enc(&joined)));
        }
    }
    // same file name somewhere in the same tool (docs copied flat with --add)
    let fname = comps.last()?.to_lowercase();
    let tool = &snap.tools[snap.doc_tool[idx]];
    let mut found = tool.docs.iter().filter(|&&j| {
        snap.docs[j]
            .path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == fname)
    });
    match (found.next(), found.next()) {
        (Some(&j), None) => Some(format!("/d/{}{suffix}", enc(&snap.slug[j]))),
        _ => None,
    }
}

// ---------------------------------------------------------------- pages

fn fmt_pill(f: Format) -> String {
    format!("<span class=\"pill fmt-{0}\">{0}</span>", f.label())
}

fn sidebar_for(snap: &Snapshot, idx: usize) -> String {
    let ti = snap.doc_tool[idx];
    let tool = &snap.tools[ti];
    let mut s = format!(
        "<a class=\"tool\" href=\"/t/{}\">{}</a><h4>{} {}</h4><ul>",
        enc(&tool.key),
        escape(&tool.key),
        tool.docs.len(),
        if tool.docs.len() == 1 {
            "document"
        } else {
            "documents"
        }
    );
    let mut last_grp = String::new();
    for &j in &tool.docs {
        let d = &snap.docs[j];
        let rest = d
            .label
            .strip_prefix(&format!("{}/", tool.key))
            .map(str::to_string)
            .unwrap_or_else(|| "Overview".to_string());
        let (grp, name) = match rest.rsplit_once('/') {
            Some((g, n)) => (g.to_string(), n.to_string()),
            None => (String::new(), rest.clone()),
        };
        let name = if name == tool.key || d.stem == "readme" && grp.is_empty() {
            "Overview".to_string()
        } else {
            name
        };
        if grp != last_grp {
            if !grp.is_empty() {
                s.push_str(&format!(
                    "<li class=\"grp\"><div class=\"grp\">{}</div></li>",
                    escape(&grp)
                ));
            }
            last_grp = grp;
        }
        s.push_str(&format!(
            "<li><a href=\"/d/{}\"{}>{}<span class=\"badge\">{}</span></a></li>",
            enc(&snap.slug[j]),
            if j == idx { " class=\"active\"" } else { "" },
            escape(&name),
            d.format.label()
        ));
    }
    s.push_str("</ul><div class=\"sep\"></div><a href=\"/\">← All tools</a>");
    s
}

fn doc_page(app: &App, slug: &str, q: &str) -> Response {
    let snap = app.snapshot();
    let Some(&idx) = snap.by_slug.get(&slug.to_lowercase()) else {
        return not_found(&format!("No document “{slug}”."));
    };
    let d = &snap.docs[idx];
    let text = match index::load(d) {
        Ok(t) => t,
        Err(e) => {
            return html_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                render_page(&Page {
                    title: "Error".into(),
                    body: format!(
                        "<div class=\"empty\"><h1>Cannot read</h1><p>{}</p></div>",
                        escape(&e)
                    ),
                    wide: true,
                    ..Page::default()
                }),
            )
        }
    };
    let map = |u: &str, img: bool| resolve_url(&snap, &app.roots, idx, u, img);
    let mut mermaid = false;
    let mut toc = String::new();
    let mut words = 0usize;
    let mut has_h1 = false;
    let content = match d.format {
        Format::Markdown => {
            let r = md::render_markdown(&text, &map);
            mermaid = r.mermaid;
            words = r.words;
            has_h1 = r.title.is_some();
            if r.toc.len() > 1 {
                toc.push_str("<h4>On this page</h4><ul>");
                for t in &r.toc {
                    toc.push_str(&format!(
                        "<li class=\"l{}\"><a href=\"#{}\">{}</a></li>",
                        t.level,
                        escape(&t.id),
                        escape(&t.text)
                    ));
                }
                toc.push_str("</ul>");
            }
            format!("<div class=\"md\">{}</div>", r.html)
        }
        Format::Html => format!(
            "<div class=\"htmldoc md\">{}</div>",
            sanitize::sanitize_document(&text, &map)
        ),
        Format::Man | Format::Text | Format::Help => {
            let l = match d.format {
                Format::Man => roff::render(&text, &app.theme, 96),
                Format::Help => plain::render_help(&text, &app.theme, 96),
                _ if roff::looks_like_roff(&text) => roff::render(&text, &app.theme, 96),
                _ => plain::render(&text, &app.theme, 96),
            };
            let (h, t) = lines::lines_to_html(&l, &app.theme);
            if t.len() > 1 {
                toc.push_str("<h4>Sections</h4><ul>");
                for (lvl, id, text) in &t {
                    toc.push_str(&format!(
                        "<li class=\"l{lvl}\"><a href=\"#{}\">{}</a></li>",
                        escape(id),
                        escape(text)
                    ));
                }
                toc.push_str("</ul>");
            }
            format!("<pre class=\"term\">{h}</pre>")
        }
    };
    let tool = &snap.tools[snap.doc_tool[idx]];
    let mut crumbs = String::from("<div class=\"crumbs\"><a href=\"/\">All docs</a>");
    crumbs.push_str(&format!(
        " / <a href=\"/t/{}\">{}</a>",
        enc(&tool.key),
        escape(&tool.key)
    ));
    if let Some(rest) = d.label.strip_prefix(&format!("{}/", tool.key)) {
        crumbs.push_str(&format!(" / {}", escape(rest)));
    }
    crumbs.push_str("</div>");
    let mut meta = format!("<div class=\"meta\">{}", fmt_pill(d.format));
    if let Some(s) = &d.section {
        meta.push_str(&format!(
            "<span class=\"pill\">section {}</span>",
            escape(s)
        ));
    }
    if words > 0 {
        meta.push_str(&format!("<span>{} min read</span>", (words / 220).max(1)));
    }
    meta.push_str(&format!("<span>updated {}</span>", ymd(snap.mtime[idx])));
    meta.push_str(&format!(
        "<a class=\"btn\" href=\"/src/{}\" target=\"_blank\">Source</a>",
        enc(&snap.slug[idx])
    ));
    meta.push_str(&format!("<a class=\"btn\" id=\"copypath\" href=\"#\" data-path=\"{}\" title=\"{}\">Copy path</a></div>", escape(&d.path.display().to_string()), escape(&d.path.display().to_string())));
    let title_h1 = if has_h1 {
        String::new()
    } else {
        format!("<h1 class=\"doc-title\">{}</h1>", escape(&d.label))
    };
    // previous / next within the tool
    let pos = tool.docs.iter().position(|&j| j == idx).unwrap_or(0);
    let nav = |j: usize, cls: &str, dir: &str| {
        format!(
            "<a class=\"{cls}\" href=\"/d/{}\"><small>{dir}</small>{}</a>",
            enc(&snap.slug[j]),
            escape(&snap.docs[j].label)
        )
    };
    let mut pager = String::new();
    if tool.docs.len() > 1 {
        pager.push_str("<div class=\"pager\">");
        pager.push_str(&if pos > 0 {
            nav(tool.docs[pos - 1], "prev", "← Previous")
        } else {
            "<span style=\"flex:1\"></span>".to_string()
        });
        pager.push_str(&if pos + 1 < tool.docs.len() {
            nav(tool.docs[pos + 1], "next", "Next →")
        } else {
            String::new()
        });
        pager.push_str("</div>");
    }
    let body = format!("<article class=\"doc\">{crumbs}{meta}{title_h1}{content}{pager}</article>");
    html_resp(
        StatusCode::OK,
        render_page(&Page {
            title: d.label.clone(),
            body,
            sidebar: sidebar_for(&snap, idx),
            scope_tool: Some(tool.key.clone()),
            toc,
            mermaid,
            q: q.to_string(),
            wide: false,
        }),
    )
}

fn home_page(app: &App) -> Response {
    let snap = app.snapshot();
    let mut cards = String::new();
    for t in &snap.tools {
        let best = t.docs[0];
        let desc = index::describe(&snap.docs[best]);
        let mut fmts: Vec<&str> = t
            .docs
            .iter()
            .map(|&j| snap.docs[j].format.label())
            .collect();
        fmts.sort();
        fmts.dedup();
        cards.push_str(&format!(
            "<a class=\"card\" href=\"/t/{}\" data-text=\"{}\"><div class=\"name\"><span>{}</span><span class=\"count\">{} {}</span></div><p>{}</p></a>\n",
            enc(&t.key),
            escape(&format!("{} {} {}", t.key.to_lowercase(), desc.to_lowercase(), fmts.join(" "))),
            escape(&t.key),
            t.docs.len(),
            if t.docs.len() == 1 { "doc" } else { "docs" },
            escape(&desc)
        ));
    }
    let mut recent_ix: Vec<usize> = (0..snap.docs.len()).collect();
    recent_ix.sort_by_key(|&i| std::cmp::Reverse(snap.mtime[i]));
    let mut recent = String::new();
    for &i in recent_ix.iter().take(8) {
        recent.push_str(&format!(
            "<a href=\"/d/{}\"><span>{}</span><small>{}</small></a>",
            enc(&snap.slug[i]),
            escape(&snap.docs[i].label),
            ymd(snap.mtime[i])
        ));
    }
    let body = format!(
        "<div class=\"hero\"><h1><b>man</b> web</h1><p>Your documentation — man pages, Markdown, HTML and text — in one place.</p><input id=\"filter\" type=\"search\" placeholder=\"Filter tools…   (press / )\" autocomplete=\"off\" aria-label=\"Filter tools\"><div class=\"stats\"><span><b>{}</b> documents</span><span><b>{}</b> tools</span><span>showing <b id=\"shown\">{}</b></span></div></div><div class=\"wrap\"><h2>Tools</h2><div class=\"grid\">{}</div>{}</div>",
        snap.docs.len(),
        snap.tools.len(),
        snap.tools.len(),
        cards,
        if recent.is_empty() { String::new() } else { format!("<h2>Recently updated</h2><div class=\"recent\">{recent}</div>") }
    );
    if snap.docs.is_empty() {
        let b = "<div class=\"empty\"><h1>No docs yet</h1><p>Add some with <code>man --add FILE-OR-FOLDER --name TOOL</code>, then reload.</p></div>".to_string();
        return html_resp(
            StatusCode::OK,
            render_page(&Page {
                title: "Home".into(),
                body: b,
                wide: true,
                ..Page::default()
            }),
        );
    }
    html_resp(
        StatusCode::OK,
        render_page(&Page {
            title: "Home".into(),
            body,
            wide: true,
            ..Page::default()
        }),
    )
}

// ---- search: scopes (`tool:words`), filters and results

enum ScopeKind {
    Tool(usize),
    Path(String),
}

enum ScopeRes {
    Found { display: String, kind: ScopeKind },
    Ambiguous(Vec<String>),
    Unknown(String),
}

/// `mpdpop` (tool or unique prefix) or `mpdpop/usage` / `mpdpop/docs` (document path prefix).
fn resolve_scope(snap: &Snapshot, text: &str) -> ScopeRes {
    let s = text.trim().trim_matches('/').to_lowercase();
    if s.is_empty() {
        return ScopeRes::Unknown(text.trim().to_string());
    }
    if s.contains('/') {
        let pre = format!("{s}/");
        let any = snap.docs.iter().any(|d| {
            let l = d.label.to_lowercase();
            l == s || l.starts_with(&pre)
        });
        return if any {
            ScopeRes::Found {
                display: s.clone(),
                kind: ScopeKind::Path(s),
            }
        } else {
            ScopeRes::Unknown(text.trim().to_string())
        };
    }
    if let Some(&t) = snap.tool_idx.get(&s) {
        return ScopeRes::Found {
            display: snap.tools[t].key.clone(),
            kind: ScopeKind::Tool(t),
        };
    }
    let mut m: Vec<usize> = snap
        .tool_idx
        .iter()
        .filter(|(k, _)| k.starts_with(&s))
        .map(|(_, v)| *v)
        .collect();
    m.sort_by_key(|&t| snap.tools[t].key.to_lowercase());
    match m.len() {
        0 => ScopeRes::Unknown(text.trim().to_string()),
        1 => ScopeRes::Found {
            display: snap.tools[m[0]].key.clone(),
            kind: ScopeKind::Tool(m[0]),
        },
        _ => ScopeRes::Ambiguous(m.iter().map(|&t| snap.tools[t].key.clone()).collect()),
    }
}

fn scope_mask(snap: &Snapshot, kind: &ScopeKind) -> Vec<bool> {
    match kind {
        ScopeKind::Tool(t) => snap.doc_tool.iter().map(|x| x == t).collect(),
        ScopeKind::Path(p) => {
            let pre = format!("{p}/");
            snap.docs
                .iter()
                .map(|d| {
                    let l = d.label.to_lowercase();
                    l == *p || l.starts_with(&pre)
                })
                .collect()
        }
    }
}

struct Outcome {
    hits: Vec<search::Hit>,
    parsed: search::Parsed,
    scope: Option<ScopeRes>,
    from_param: bool,
    notes: Vec<String>,
    /// words to highlight inside an opened document
    hl: String,
}

fn do_search(snap: &Arc<Snapshot>, app: &App, q: &str, in_param: &str, limit: usize) -> Outcome {
    let mut parsed = search::parse(q);
    let mut scope: Option<ScopeRes> = None;
    let mut from_param = false;
    if let Some((text, implicit)) = parsed.scope.clone() {
        let r = resolve_scope(snap, &text);
        if implicit && matches!(r, ScopeRes::Unknown(_)) {
            // `word:` was just text (a URL, "key: value", …)
            parsed = search::parse_with(q, false);
        } else {
            scope = Some(r);
        }
    }
    if scope.is_none() && parsed.scope.is_none() && !in_param.trim().is_empty() {
        scope = Some(resolve_scope(snap, in_param));
        from_param = true;
    }
    let mut notes: Vec<String> = Vec::new();
    if let Some(f) = &parsed.fmt_bad {
        notes.push(format!(
            "Unknown format “{f}” — use man, md, html, text or help."
        ));
    }
    let typed = parsed
        .scope
        .as_ref()
        .map_or_else(|| in_param.to_string(), |s| s.0.clone());
    let mut blocked = false;
    match &scope {
        Some(ScopeRes::Ambiguous(c)) => {
            blocked = true;
            notes.push(format!(
                "“{typed}” matches several tools: {}. Type a longer name.",
                c.join(", ")
            ));
        }
        Some(ScopeRes::Unknown(t)) => {
            blocked = true;
            notes.push(format!("No tool or document matches “{t}”."));
        }
        _ => {}
    }
    let mask = match &scope {
        Some(ScopeRes::Found { kind, .. }) => Some(scope_mask(snap, kind)),
        _ => None,
    };
    let browse = mask.is_some() || parsed.fmt.is_some();
    let hits = if blocked {
        Vec::new()
    } else {
        let ix = snap
            .search
            .get_or_init(|| Arc::new(search::build(&snap.docs, &app.theme)))
            .clone();
        let keep = |i: usize| mask.as_ref().is_none_or(|m| m[i]);
        search::query(&ix, &snap.docs, &parsed, &keep, browse, limit)
    };
    let hl = parsed.positives().join(" ");
    Outcome {
        hits,
        parsed,
        scope,
        from_param,
        notes,
        hl,
    }
}

fn chip(kind: &str, value: &str, remove_href: &str) -> String {
    format!(
        "<span class=\"chip\">{kind}: <b>{}</b><a href=\"{}\" aria-label=\"Remove filter\" title=\"Remove\">✕</a></span>",
        escape(value),
        escape(remove_href)
    )
}

const TIPS: &str = "<details class=\"tips\"><summary>Search tips</summary><table><tr><td><code>mpdpop:fade</code></td><td>only inside the tool <i>mpdpop</i> (a unique prefix is enough: <code>mpd:fade</code>); <code>mpdpop:</code> alone lists its documents</td></tr><tr><td><code>mpdpop/usage:keys</code></td><td>only inside one document or sub-folder</td></tr><tr><td><code>\"exact phrase\"</code></td><td>the words in that order</td></tr><tr><td><code>!draft</code></td><td>exclude documents containing the word</td></tr><tr><td><code>fmt:md</code></td><td>only one format: <code>md</code>, <code>man</code>, <code>html</code>, <code>text</code>, <code>help</code></td></tr><tr><td><code>in:tool</code></td><td>same as <code>tool:</code> but explicit; combine freely: <code>in:mpdpop fmt:md \"fade lines\" !beta</code></td></tr></table><p>All words must match. Names rank above descriptions above body text.</p></details>";

fn search_page(app: &App, q: &str, in_param: &str) -> Response {
    let snap = app.snapshot();
    let t0 = Instant::now();
    let o = do_search(&snap, app, q, in_param, 60);
    let hidden_in = if o.from_param {
        format!(
            "<input type=\"hidden\" name=\"in\" value=\"{}\">",
            escape(in_param)
        )
    } else {
        String::new()
    };
    let in_suffix = if o.from_param {
        format!("&in={}", enc(in_param))
    } else {
        String::new()
    };
    let mut body = format!(
        "<div class=\"results\"><h1>Search</h1><form action=\"/search\" method=\"get\"><input name=\"q\" type=\"search\" value=\"{}\" autofocus aria-label=\"Search\" placeholder=\"words · tool:words · &quot;phrase&quot; · fmt:md · !exclude\">{hidden_in}<button type=\"submit\">Search</button></form>",
        escape(q)
    );
    let mut chips = String::new();
    let mut scope_label = String::new();
    if let Some(ScopeRes::Found { display, .. }) = &o.scope {
        let href = if o.from_param {
            format!("/search?q={}", enc(q))
        } else {
            format!(
                "/search?q={}{in_suffix}",
                enc(&o.parsed.without(search::Tk::Scope))
            )
        };
        chips.push_str(&chip("in", display, &href));
        scope_label = format!(" · in {}", escape(display));
    }
    if let Some(f) = o.parsed.fmt {
        chips.push_str(&chip(
            "fmt",
            f.label(),
            &format!(
                "/search?q={}{in_suffix}",
                enc(&o.parsed.without(search::Tk::Fmt))
            ),
        ));
    }
    if !chips.is_empty() {
        body.push_str(&format!("<div class=\"chips\">{chips}</div>"));
    }
    for n in &o.notes {
        body.push_str(&format!("<p class=\"note\">{}</p>", escape(n)));
    }
    let has_query = !q.trim().is_empty() || !in_param.trim().is_empty();
    if !has_query {
        body.push_str("<p class=\"sub\">Type words to search every document (all words must match). Narrow it down with <code>tool:words</code>, <code>\"a phrase\"</code>, <code>!exclude</code>, <code>fmt:md</code> — see the tips below.</p>");
    } else if o.hits.is_empty() {
        if o.notes.is_empty() {
            body.push_str(&format!(
                "<div class=\"empty\"><h1>No results</h1><p>Nothing matches “{}”{}.</p></div>",
                escape(q),
                scope_label
            ));
        }
    } else {
        body.push_str(&format!(
            "<p class=\"sub\">{} result{}{} · {} ms</p>",
            o.hits.len(),
            if o.hits.len() == 1 { "" } else { "s" },
            scope_label,
            t0.elapsed().as_millis()
        ));
        for h in &o.hits {
            let d = &snap.docs[h.idx];
            let sn = if h.snippet.is_empty() {
                escape(&index::describe(d))
            } else {
                h.snippet.clone()
            };
            let link_q = if o.hl.is_empty() {
                String::new()
            } else {
                format!("?q={}", enc(&o.hl))
            };
            body.push_str(&format!(
                "<div class=\"hit-item\"><div class=\"t\"><a href=\"/d/{}{link_q}\">{}</a> {}</div><div class=\"sn\">{sn}</div><div class=\"p\">{}</div></div>",
                enc(&snap.slug[h.idx]),
                escape(&d.label),
                fmt_pill(d.format),
                escape(&d.path.display().to_string())
            ));
        }
    }
    body.push_str(TIPS);
    body.push_str("</div>");
    html_resp(
        StatusCode::OK,
        render_page(&Page {
            title: format!("Search: {q}"),
            body,
            wide: true,
            q: q.to_string(),
            ..Page::default()
        }),
    )
}

fn api_search(app: &App, q: &str, in_param: &str, limit: usize) -> Response {
    let snap = app.snapshot();
    let o = do_search(&snap, app, q, in_param, limit.clamp(1, 50));
    let items: Vec<String> = o
        .hits
        .iter()
        .map(|h| {
            let d = &snap.docs[h.idx];
            format!(
                "{{\"label\":{},\"url\":{},\"fmt\":{},\"desc\":{},\"snippet\":{}}}",
                json_str(&d.label),
                json_str(&format!("/d/{}", enc(&snap.slug[h.idx]))),
                json_str(d.format.label()),
                json_str(&index::describe(d)),
                json_str(&h.snippet)
            )
        })
        .collect();
    let scope = match &o.scope {
        Some(ScopeRes::Found { display, .. }) => json_str(display),
        _ => "null".to_string(),
    };
    // offer "search only in <tool>" while the user is still typing a single word
    let qt = q.trim();
    let mut scopes: Vec<String> = Vec::new();
    if o.scope.is_none()
        && qt.chars().count() >= 2
        && !qt.contains(char::is_whitespace)
        && !qt.contains(':')
    {
        let ql = qt.to_lowercase();
        scopes = snap
            .tools
            .iter()
            .filter(|t| t.key.to_lowercase().starts_with(&ql))
            .take(3)
            .map(|t| json_str(&t.key))
            .collect();
    }
    json_resp(format!(
        "{{\"scope\":{scope},\"note\":{},\"hl\":{},\"scopes\":[{}],\"items\":[{}]}}",
        json_str(o.notes.first().map_or("", String::as_str)),
        json_str(&o.hl),
        scopes.join(","),
        items.join(",")
    ))
}

// ---------------------------------------------------------------- handlers

async fn home_h(State(app): State<Arc<App>>) -> Response {
    tokio::task::spawn_blocking(move || home_page(&app))
        .await
        .unwrap_or_else(|_| not_found("internal error"))
}

async fn doc_h(State(app): State<Arc<App>>, AxPath(slug): AxPath<String>, uri: Uri) -> Response {
    let q = query_param(&uri, "q").unwrap_or_default();
    tokio::task::spawn_blocking(move || doc_page(&app, &slug, &q))
        .await
        .unwrap_or_else(|_| not_found("internal error"))
}

async fn tool_h(State(app): State<Arc<App>>, AxPath(tool): AxPath<String>) -> Response {
    let snap = tokio::task::spawn_blocking(move || app.snapshot()).await;
    let Ok(snap) = snap else {
        return not_found("internal error");
    };
    let key = tool.to_lowercase();
    let ti = snap.tool_idx.get(&key).copied().or_else(|| {
        let m: Vec<usize> = snap
            .tool_idx
            .iter()
            .filter(|(k, _)| k.starts_with(&key))
            .map(|(_, v)| *v)
            .collect();
        (m.len() == 1).then(|| m[0])
    });
    match ti {
        Some(t) => {
            Redirect::to(&format!("/d/{}", enc(&snap.slug[snap.tools[t].docs[0]]))).into_response()
        }
        None => not_found(&format!("No tool “{tool}”.")),
    }
}

async fn search_h(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let q = query_param(&uri, "q").unwrap_or_default();
    let scope = query_param(&uri, "in").unwrap_or_default();
    tokio::task::spawn_blocking(move || search_page(&app, &q, &scope))
        .await
        .unwrap_or_else(|_| not_found("internal error"))
}

async fn api_search_h(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let q = query_param(&uri, "q").unwrap_or_default();
    let scope = query_param(&uri, "in").unwrap_or_default();
    let limit = query_param(&uri, "limit")
        .and_then(|l| l.parse().ok())
        .unwrap_or(10);
    tokio::task::spawn_blocking(move || api_search(&app, &q, &scope, limit))
        .await
        .unwrap_or_else(|_| not_found("internal error"))
}

async fn src_h(State(app): State<Arc<App>>, AxPath(slug): AxPath<String>) -> Response {
    let r = tokio::task::spawn_blocking(move || {
        let snap = app.snapshot();
        let idx = *snap.by_slug.get(&slug.to_lowercase())?;
        index::load(&snap.docs[idx]).ok()
    })
    .await;
    match r {
        Ok(Some(t)) => resp(StatusCode::OK, "text/plain; charset=utf-8", t),
        _ => not_found("No such document."),
    }
}

async fn raw_h(State(app): State<Arc<App>>, AxPath(path): AxPath<String>) -> Response {
    let Some((ri, rel)) = path.split_once('/') else {
        return not_found("bad path");
    };
    let Some(root) = ri.parse::<usize>().ok().and_then(|i| app.roots.get(i)) else {
        return not_found("bad root");
    };
    let Some(ctype) = asset_type(rel) else {
        return not_found("type not served");
    };
    if rel.split(['/', '\\']).any(|c| c == "..") || rel.starts_with('/') || rel.contains(':') {
        return not_found("bad path");
    }
    let full = root.join(rel);
    let (Ok(canon), Ok(root_c)) = (full.canonicalize(), root.canonicalize()) else {
        return not_found("not found");
    };
    if !canon.starts_with(&root_c) {
        return not_found("outside the docs folder");
    }
    match std::fs::read(&canon) {
        Ok(bytes) => {
            let mut r = resp(StatusCode::OK, ctype, bytes);
            r.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("max-age=60"),
            );
            if ctype == "image/svg+xml" {
                r.headers_mut().insert(
                    HeaderName::from_static("content-security-policy"),
                    HeaderValue::from_static(
                        "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:",
                    ),
                );
            }
            r
        }
        Err(_) => not_found("not found"),
    }
}

async fn asset_h(
    State(app): State<Arc<App>>,
    AxPath(name): AxPath<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    let mut r = match name.as_str() {
        "app.css" => resp(StatusCode::OK, "text/css; charset=utf-8", app.css.clone()),
        "syntax.css" => resp(
            StatusCode::OK,
            "text/css; charset=utf-8",
            app.syntax_css.clone(),
        ),
        "app.js" => resp(StatusCode::OK, "text/javascript; charset=utf-8", JS),
        "theme.js" => resp(StatusCode::OK, "text/javascript; charset=utf-8", THEME_JS),
        "favicon.svg" => resp(StatusCode::OK, "image/svg+xml", FAVICON),
        "mermaid.min.js" => {
            let accepts_gzip = headers
                .get(header::ACCEPT_ENCODING)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("gzip"));
            if accepts_gzip {
                let mut r = resp(StatusCode::OK, "text/javascript; charset=utf-8", MERMAID_GZ);
                r.headers_mut()
                    .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
                r.headers_mut()
                    .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
                r
            } else {
                use std::io::Read;
                let mut out = Vec::new();
                let _ = flate2::read::GzDecoder::new(MERMAID_GZ).read_to_end(&mut out);
                resp(StatusCode::OK, "text/javascript; charset=utf-8", out)
            }
        }
        _ => return not_found("no such asset"),
    };
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("max-age=300"),
    );
    r
}

async fn guard(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    if app.loopback {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        let name = if let Some(rest) = host.strip_prefix('[') {
            rest.split(']').next().unwrap_or("").to_string()
        } else {
            host.split(':').next().unwrap_or("").to_string()
        };
        if !app.hosts.iter().any(|h| *h == name.to_lowercase()) {
            return resp(
                StatusCode::FORBIDDEN,
                "text/plain; charset=utf-8",
                "forbidden host",
            );
        }
    }
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    let is_html = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if is_html && !h.contains_key("content-security-policy") {
        h.insert(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("default-src 'self'; img-src 'self' data: https: http:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"),
        );
    }
    r
}

// ---------------------------------------------------------------- startup

fn syntax_css() -> String {
    let dark = theme::by_name("fruity")
        .map(|t| highlight::css_for(&t.syn, ":root[data-theme=\"dark\"]"))
        .unwrap_or_default();
    let ts = syntect::highlighting::ThemeSet::load_defaults();
    let light = ts
        .themes
        .get("InspiredGitHub")
        .map(|t| highlight::css_for(t, ":root[data-theme=\"light\"]"))
        .unwrap_or_default();
    format!("{light}{dark}")
}

fn bind(host: &str, port: u16) -> Result<(TcpListener, SocketAddr), String> {
    let ip: IpAddr = if host == "localhost" {
        IpAddr::from([127, 0, 0, 1])
    } else {
        host.parse()
            .map_err(|_| format!("bad --host '{host}' (use an IP address or localhost)"))?
    };
    let mut last = String::new();
    for p in port..=port.saturating_add(20) {
        match TcpListener::bind(SocketAddr::new(ip, p)) {
            Ok(l) => {
                let a = l.local_addr().map_err(|e| e.to_string())?;
                return Ok((l, a));
            }
            Err(e) => last = e.to_string(),
        }
        if port == 0 {
            break;
        }
    }
    Err(format!("cannot listen on {host}:{port}: {last}"))
}

fn initial_path(app: &App, target: &[String]) -> String {
    if target.is_empty() {
        return "/".into();
    }
    let snap = app.snapshot();
    let docs = &snap.docs;
    let hits: Vec<usize> = {
        let found = index::find(docs, &target[0], None);
        found
            .iter()
            .filter_map(|f| docs.iter().position(|d| std::ptr::eq(d, *f)))
            .collect()
    };
    let pick = if target.len() > 1 && !hits.is_empty() {
        let refs: Vec<&Doc> = hits.iter().map(|&i| &docs[i]).collect();
        match index::topic(&refs, &target[1]) {
            index::Topic::Found(v) => v
                .first()
                .and_then(|f| docs.iter().position(|d| std::ptr::eq(d, *f))),
            _ => None,
        }
    } else {
        hits.first().copied()
    };
    match pick {
        Some(i) => format!("/d/{}", enc(&snap.slug[i])),
        None => format!("/search?q={}", enc(&target.join(" "))),
    }
}

fn open_browser(url: &str) {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    let _ = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn serve(opts: Options) -> Result<(), String> {
    let (listener, addr) = bind(&opts.host, opts.port)?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let roots: Vec<PathBuf> = opts
        .roots
        .iter()
        .map(|r| {
            r.canonicalize()
                .map(strip_unc)
                .unwrap_or_else(|_| r.clone())
        })
        .collect();
    let docs = index::scan(&roots);
    let stamp = stamp_of(&docs);
    let snap = build_snapshot(&roots, docs, stamp);
    let (ndocs, ntools) = (snap.docs.len(), snap.tools.len());
    let loopback = addr.ip().is_loopback();
    let mut hosts: Vec<String> = vec!["localhost".into(), "127.0.0.1".into(), "::1".into()];
    hosts.push(opts.host.to_lowercase());
    let th = theme::by_name("fruity").ok_or("theme")?;
    let app = Arc::new(App {
        roots,
        snap: RwLock::new(Arc::new(snap)),
        last: Mutex::new(Instant::now()),
        theme: th,
        css: CSS.to_string(),
        syntax_css: syntax_css(),
        loopback,
        hosts,
    });
    let target = initial_path(&app, &opts.target);
    let shown_host = if addr.ip().is_unspecified() {
        "localhost".to_string()
    } else if addr.ip().is_ipv6() {
        format!("[{}]", addr.ip())
    } else {
        addr.ip().to_string()
    };
    let url = format!("http://{shown_host}:{}", addr.port());
    let router = Router::new()
        .route("/", get(home_h))
        .route("/d/{*slug}", get(doc_h))
        .route("/t/{*tool}", get(tool_h))
        .route("/search", get(search_h))
        .route("/api/search", get(api_search_h))
        .route("/src/{*slug}", get(src_h))
        .route("/raw/{*path}", get(raw_h))
        .route("/assets/{name}", get(asset_h))
        .route("/healthz", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app);
    println!("winman web: {url}/   ({ndocs} docs, {ntools} tools)   Ctrl+C to stop");
    if target != "/" {
        println!("page: {url}{target}");
    }
    if !loopback {
        eprintln!(
            "warning: listening on {} — anyone on your network can read these docs",
            addr.ip()
        );
    }
    if opts.open {
        open_browser(&format!("{url}{target}"));
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let l = tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
        axum::serve(l, router)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
            .map_err(|e| e.to_string())
    })
}

fn strip_unc(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(enc("a b/ü"), "a%20b/%C3%BC");
        assert_eq!(pct_decode("a%20b+c%2"), "a b c%2");
        assert_eq!(json_str("a\"b\n"), "\"a\\\"b\\n\"");
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(1_700_000_000), "2023-11-14");
        let u: Uri = "/search?q=hello+world%21&limit=5".parse().unwrap();
        assert_eq!(query_param(&u, "q").as_deref(), Some("hello world!"));
        assert_eq!(query_param(&u, "limit").as_deref(), Some("5"));
        assert!(
            has_scheme("https://x")
                && has_scheme("mailto:a@b")
                && !has_scheme("docs/a:b.md")
                && !has_scheme("a.md")
        );
    }
}
