//! End-to-end tests of `man --web`: a real server process and raw HTTP requests.
#![cfg(feature = "web")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

struct Server {
    child: Child,
    port: u16,
    root: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Resp {
    status: u16,
    headers: String,
    body: String,
}

fn put(root: &std::path::Path, rel: &str, content: &str) {
    let p = root.join("docs").join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, content).unwrap();
}

fn start(tag: &str) -> Server {
    start_with(tag, &[])
}

fn start_with(tag: &str, extra: &[(&str, &str)]) -> Server {
    let root = std::env::temp_dir().join(format!("winman-web-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    put(
        &root,
        "mpd-lyrics/README.md",
        "# mpd-lyrics\n\nSynchronised lyrics. See [Usage](USAGE.md), [arch](docs/architecture.md) and ![logo](assets/logo.svg).\n\n## Flow\n\n```mermaid\ngraph TD; A-->B;\n```\n\n```rust\nfn main() {}\n```\n\n<script>alert(1)</script>\n<img src=x onerror=alert(2)>\n\n[bad](javascript:alert(3))\n\n## Options\n\ntext\n",
    );
    put(
        &root,
        "mpd-lyrics/USAGE.md",
        "# Usage\n\nShows lines. Zebracrossing keyword.\n\n## Keys\n\nq quits.\n",
    );
    put(
        &root,
        "mpd-lyrics/docs/architecture.md",
        "# Architecture\n\nSmall packages.\n",
    );
    put(
        &root,
        "mpd-lyrics/assets/logo.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"/>",
    );
    put(&root, "tmux.1", ".TH TMUX 1\n.SH NAME\ntmux \\- terminal multiplexer\n.SH DESCRIPTION\nThe \\fBtmux\\fR tool.\n");
    put(
        &root,
        "other-tool/README.md",
        "# other-tool\n\nAlso mentions zebracrossing, plus a draft marker.\n",
    );
    for (rel, text) in extra {
        put(&root, rel, text);
    }
    fs::write(root.join("secret.png"), "not for you").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_man"))
        .args(["--web", "--no-open", "--port", "0"])
        .env("WINMAN_HOME", root.join("docs"))
        .env("WINMAN_CACHE", root.join("cache"))
        .env_remove("WINMAN_PATH")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let port: u16 = line
        .split("127.0.0.1:")
        .nth(1)
        .and_then(|r| r.split('/').next())
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("no port in {line:?}"));
    Server { child, port, root }
}

fn get_with(s: &Server, path: &str, host: Option<&str>, extra: &str) -> Resp {
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    let host = host.map_or_else(|| format!("127.0.0.1:{}", s.port), str::to_string);
    write!(
        c,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{extra}\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    c.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    Resp {
        status,
        headers: head.to_string(),
        body: body.to_string(),
    }
}

fn get(s: &Server, path: &str) -> Resp {
    get_with(s, path, None, "")
}

#[test]
fn pages_render_with_mermaid_highlighting_and_rewritten_links() {
    let s = start("pages");
    let r = get(&s, "/");
    assert_eq!(r.status, 200);
    assert!(
        r.body.contains("mpd-lyrics") && r.body.contains("tmux") && r.body.contains("3 docs"),
        "{}",
        r.body
    );
    assert_eq!(get(&s, "/healthz").body.trim(), "ok");
    for p in ["/", "/d/mpd-lyrics", "/search?q=x", "/d/nope"] {
        let b = get(&s, p).body;
        assert!(
            b.contains("class=\"sitefoot\"")
                && b.contains("Hadi Cahyadi")
                && b.contains("mailto:cumulus13@gmail.com")
                && b.contains("name=\"author\" content=\"Hadi Cahyadi\""),
            "footer missing on {p}"
        );
    }

    let r = get(&s, "/d/mpd-lyrics");
    assert_eq!(r.status, 200);
    let b = &r.body;
    assert!(
        b.contains("<pre class=\"mermaid\" data-src=\"graph TD; A--&gt;B;\">"),
        "{b}"
    );
    assert!(
        b.contains("/assets/mermaid.min.js"),
        "mermaid script only on pages that need it"
    );
    assert!(b.contains("<span class=\"s-"), "server-side highlighting");
    assert!(
        b.contains("href=\"/d/mpd-lyrics/usage\"")
            && b.contains("href=\"/d/mpd-lyrics/docs/architecture\""),
        "{b}"
    );
    assert!(
        b.contains("src=\"/raw/0/mpd-lyrics/assets/logo.svg\""),
        "{b}"
    );
    assert!(
        !b.contains("<script>alert") && !b.contains("onerror") && !b.contains("javascript:"),
        "{b}"
    );
    assert!(
        b.contains("id=\"flow\"") && b.contains("class=\"toc\""),
        "{b}"
    );
    assert!(
        r.headers
            .to_lowercase()
            .contains("content-security-policy: default-src 'self'"),
        "{}",
        r.headers
    );

    // page without diagrams does not load mermaid
    assert!(!get(&s, "/d/mpd-lyrics/usage")
        .body
        .contains("mermaid.min.js"));
    // man page via roff renderer, with section anchors
    let r = get(&s, "/d/tmux");
    assert!(
        r.body.contains("class=\"term\"")
            && r.body.contains("class=\"t-h1\"")
            && r.body.contains("id=\"description\""),
        "{}",
        r.body
    );
    assert_eq!(get(&s, "/d/nope").status, 404);
}

#[test]
fn search_api_redirects_and_assets() {
    let s = start("search");
    let r = get(&s, "/search?q=zebracrossing");
    assert!(
        r.body.contains("mpd-lyrics/USAGE") && r.body.contains("<mark>Zebracrossing</mark>"),
        "{}",
        r.body
    );
    assert!(get(&s, "/search?q=zzzznothing").body.contains("No results"));
    let r = get(&s, "/api/search?q=zebra&limit=5");
    assert!(r.headers.to_lowercase().contains("application/json"));
    assert!(
        r.body.starts_with("{\"scope\":null")
            && r.body.contains("\"label\":\"mpd-lyrics/USAGE\"")
            && r.body.contains("\"url\":\"/d/mpd-lyrics/usage\""),
        "{}",
        r.body
    );
    let r = get(&s, "/t/mpd");
    assert_eq!(r.status, 303);
    assert!(
        r.headers.contains("location: /d/mpd-lyrics"),
        "{}",
        r.headers
    );
    assert_eq!(get(&s, "/assets/app.css").status, 200);
    assert!(get(&s, "/assets/syntax.css")
        .body
        .contains(":root[data-theme=\"dark\"] .s-"));
    let r = get_with(
        &s,
        "/assets/mermaid.min.js",
        None,
        "Accept-Encoding: gzip\r\n",
    );
    assert!(
        r.headers.to_lowercase().contains("content-encoding: gzip"),
        "{}",
        r.headers
    );
    assert_eq!(
        get(&s, "/src/mpd-lyrics/usage").body.lines().next(),
        Some("# Usage")
    );
}

#[test]
fn security_host_guard_and_raw_files() {
    let s = start("sec");
    assert_eq!(get_with(&s, "/", Some("evil.example"), "").status, 403);
    assert_eq!(
        get_with(&s, "/", Some(&format!("localhost:{}", s.port)), "").status,
        200
    );
    let r = get(&s, "/raw/0/mpd-lyrics/assets/logo.svg");
    assert_eq!(r.status, 200);
    assert!(
        r.headers.to_lowercase().contains("sandbox"),
        "{}",
        r.headers
    );
    assert_eq!(get(&s, "/raw/0/%2e%2e/secret.png").status, 404);
    assert_eq!(get(&s, "/raw/0/../secret.png").status, 404);
    assert_eq!(get(&s, "/raw/9/x.png").status, 404);
    assert_eq!(
        get(&s, "/raw/0/mpd-lyrics/README.md").status,
        404,
        "only asset types are served"
    );
}

#[test]
fn picks_up_new_docs_while_running() {
    let s = start("live");
    assert_eq!(get(&s, "/d/fresh").status, 404);
    put(&s.root, "fresh.md", "# Fresh\n\nbrand new doc\n");
    std::thread::sleep(std::time::Duration::from_millis(2600));
    let r = get(&s, "/d/fresh");
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("brand new doc"));
    assert!(get(&s, "/search?q=brand+new").body.contains("fresh"));
}

#[test]
fn cli_arguments_choose_the_first_page() {
    let root = std::env::temp_dir().join(format!("winman-web-target-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    put(&root, "mpd-lyrics/README.md", "# mpd-lyrics\n");
    put(&root, "mpd-lyrics/USAGE.md", "# Usage\n");
    let run = |args: &[&str]| -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_man"))
            .args(["--web", "--no-open", "--port", "0"])
            .args(args)
            .env("WINMAN_HOME", root.join("docs"))
            .env("WINMAN_CACHE", root.join("cache"))
            .env_remove("WINMAN_PATH")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut rd = BufReader::new(child.stdout.take().unwrap());
        let (mut a, mut b) = (String::new(), String::new());
        rd.read_line(&mut a).unwrap();
        if !args.is_empty() {
            rd.read_line(&mut b).unwrap();
        }
        let _ = child.kill();
        let _ = child.wait();
        b
    };
    assert!(run(&["mpd-lyrics", "usage"])
        .trim_end()
        .ends_with("/d/mpd-lyrics/usage"));
    assert!(run(&["mpd"]).is_empty() || run(&["mpd-lyrics"]).trim_end().ends_with("/d/mpd-lyrics"));
    assert!(run(&["unknown", "thing"])
        .trim_end()
        .ends_with("/search?q=unknown%20thing"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn scoped_search_syntax_filters_and_chips() {
    let s = start("scope");
    let all = get(&s, "/search?q=zebracrossing").body;
    assert!(
        all.contains("mpd-lyrics/USAGE") && all.contains(">other-tool<"),
        "{all}"
    );

    // `tool:words`, with a unique prefix
    let b = get(&s, "/search?q=mpd:zebracrossing").body;
    assert!(
        b.contains("mpd-lyrics/USAGE") && !b.contains(">other-tool<"),
        "{b}"
    );
    assert!(
        b.contains("class=\"chip\"")
            && b.contains("in: <b>mpd-lyrics</b>")
            && b.contains("href=\"/search?q=zebracrossing\""),
        "{b}"
    );
    assert!(
        b.contains("in mpd-lyrics"),
        "result count mentions the scope: {b}"
    );

    // one document / sub-folder, and browsing a scope with no words
    let b = get(&s, "/search?q=mpd-lyrics/usage:keys").body;
    assert!(
        b.contains("mpd-lyrics/USAGE") && !b.contains(">mpd-lyrics</a>"),
        "{b}"
    );
    let b = get(&s, "/search?q=mpd-lyrics:").body;
    assert!(
        b.contains("3 results")
            && b.contains("mpd-lyrics/docs/architecture")
            && b.contains("mpd-lyrics/USAGE"),
        "{b}"
    );

    // explicit `in:`, the `in` form parameter, and removing the chip
    assert!(!get(&s, "/search?q=in:mpd-lyrics+zebracrossing")
        .body
        .contains(">other-tool<"));
    let b = get(&s, "/search?q=zebracrossing&in=other-tool").body;
    assert!(
        b.contains(">other-tool<")
            && !b.contains("mpd-lyrics/USAGE")
            && b.contains("name=\"in\" value=\"other-tool\""),
        "{b}"
    );

    // unresolved shorthand is just text; explicit unknown scope explains itself
    assert!(get(&s, "/search?q=nosuchtool:zebracrossing")
        .body
        .contains("No results"));
    let b = get(&s, "/search?q=in:nosuchtool+zebracrossing").body;
    assert!(
        b.contains("No tool or document matches") && !b.contains("hit-item"),
        "{b}"
    );

    // phrases, exclusions, formats
    assert!(get(&s, "/search?q=%22also+mentions%22")
        .body
        .contains(">other-tool<"));
    assert!(!get(&s, "/search?q=zebracrossing+!draft")
        .body
        .contains(">other-tool<"));
    let b = get(&s, "/search?q=fmt:man").body;
    assert!(
        b.contains(">tmux<") && !b.contains("mpd-lyrics/USAGE") && b.contains("fmt: <b>man</b>"),
        "{b}"
    );
    assert!(get(&s, "/search?q=fmt:nope+x")
        .body
        .contains("Unknown format"));
    assert!(get(&s, "/search?q=x").body.contains("Search tips"));
}

#[test]
fn ambiguous_scope_and_api_completion() {
    let s = start_with(
        "amb",
        &[("mpd-extra/README.md", "# mpd-extra\n\nzebracrossing too\n")],
    );
    let b = get(&s, "/search?q=mpd:zebracrossing").body;
    assert!(
        b.contains("matches several tools: mpd-extra, mpd-lyrics") && !b.contains("hit-item"),
        "{b}"
    );
    let b = get(&s, "/search?q=mpd-l:zebracrossing").body;
    assert!(
        b.contains("mpd-lyrics/USAGE") && !b.contains("mpd-extra"),
        "{b}"
    );

    let r = get(&s, "/api/search?q=mpd-l:zebra&limit=5").body;
    assert!(
        r.starts_with("{\"scope\":\"mpd-lyrics\"")
            && r.contains("\"hl\":\"zebra\"")
            && r.contains("mpd-lyrics/USAGE"),
        "{r}"
    );
    let r = get(&s, "/api/search?q=zebracrossing&in=other-tool").body;
    assert!(
        r.starts_with("{\"scope\":\"other-tool\"") && !r.contains("mpd-lyrics/USAGE"),
        "{r}"
    );
    let r = get(&s, "/api/search?q=mpd").body;
    assert!(
        r.contains("\"scopes\":[\"mpd-extra\",\"mpd-lyrics\"]"),
        "{r}"
    );
    let r = get(&s, "/api/search?q=mpd:").body;
    assert!(r.contains("\"note\":\"“mpd” matches several tools"), "{r}");
}

#[test]
fn doc_pages_offer_the_tool_scope_toggle() {
    let s = start("toggle");
    let b = get(&s, "/d/mpd-lyrics/usage").body;
    assert!(
        b.contains("id=\"scope\"")
            && b.contains("data-scope=\"mpd-lyrics\"")
            && b.contains("name=\"in\" id=\"inscope\" value=\"mpd-lyrics\" disabled"),
        "{b}"
    );
    assert!(!get(&s, "/").body.contains("id=\"scope\""));
    // highlight words survive the round trip from the results page
    assert!(get(&s, "/search?q=mpd-lyrics:zebracrossing")
        .body
        .contains("/d/mpd-lyrics/usage?q=zebracrossing"));
}
