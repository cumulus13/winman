//! End-to-end tests: run the real binary against a temporary docs folder.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

struct Env {
    root: PathBuf,
    home: PathBuf,
}

impl Env {
    fn new(tag: &str) -> Env {
        let root = std::env::temp_dir().join(format!("winman-test-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("docs");
        fs::create_dir_all(&home).unwrap();
        Env { root, home }
    }

    fn put(&self, rel: &str, content: &str) {
        let p = self.home.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_man"));
        c.env("WINMAN_HOME", &self.home)
            .env("WINMAN_CACHE", self.root.join("cache"))
            .env_remove("WINMAN_PATH")
            .env_remove("MAN_PAGER")
            .env_remove("PAGER")
            .env_remove("WINMAN_THEME")
            .env_remove("MANWIDTH")
            .env("NO_COLOR", "1");
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        self.cmd().args(args).output().unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const MAN_PAGE: &str = ".TH MYTOOL 1 \"2026-01-01\" \"mytool 1.0\" \"My Manual\"\n.SH NAME\nmytool \\- frobnicates things\n.SH OPTIONS\n.TP\n.B \\-v\nBe verbose.\n";

#[test]
fn renders_man_page_by_name() {
    let e = Env::new("man");
    e.put("mytool.1", MAN_PAGER_FIX);
    let o = e.run(&["mytool"]);
    assert!(o.status.success(), "{}", err(&o));
    let s = out(&o);
    assert!(s.contains("MYTOOL(1)"), "{s}");
    assert!(s.contains("mytool - frobnicates things"), "{s}");
    assert!(s.contains("-v    Be verbose."), "{s}");
}
const MAN_PAGER_FIX: &str = MAN_PAGE;

#[test]
fn matches_folder_name_and_prefers_man_over_markdown() {
    let e = Env::new("folder");
    e.put("mytool/README.md", "# mytool\n\nReadme body.\n");
    e.put("mytool/notes.txt", "plain notes\n");
    let s = out(&e.run(&["MyTool.exe"]));
    assert!(s.contains("Readme body."), "{s}");
    assert!(s.contains("Also in mytool: notes"), "{s}");

    e.put("mytool.1", MAN_PAGE);
    let s = out(&e.run(&["mytool"]));
    assert!(s.contains("frobnicates"), "{s}");
}

#[test]
fn all_flag_shows_everything() {
    let e = Env::new("all");
    e.put("a/x.md", "# X\n\nmarkdown doc\n");
    e.put("x.txt", "text doc\n");
    let s = out(&e.run(&["-a", "x"]));
    assert!(s.contains("markdown doc") && s.contains("text doc"), "{s}");
}

#[test]
fn section_argument() {
    let e = Env::new("sec");
    e.put("man1/foo.1", ".TH FOO 1\n.SH NAME\nfoo \\- one\n");
    e.put("man5/foo.5", ".TH FOO 5\n.SH NAME\nfoo \\- five\n");
    assert!(out(&e.run(&["5", "foo"])).contains("foo - five"));
    assert!(out(&e.run(&["1", "foo"])).contains("foo - one"));
    assert!(out(&e.run(&["foo"])).contains("foo - one"));
    let o = e.run(&["--no-fallback", "3", "foo"]);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn where_and_not_found() {
    let e = Env::new("where");
    e.put("pipinfo.md", "# pipinfo\n");
    let o = e.run(&["-w", "pipinfo"]);
    assert!(out(&o).trim().ends_with("pipinfo.md"));
    let o = e.run(&["--no-fallback", "pipnfo"]);
    assert_eq!(o.status.code(), Some(1));
    let s = err(&o);
    assert!(
        s.contains("no manual entry for 'pipnfo'") && s.contains("did you mean: pipinfo"),
        "{s}"
    );
}

#[test]
fn gzip_pages_and_so_aliases() {
    let e = Env::new("gz");
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(MAN_PAGE.as_bytes()).unwrap();
    let bytes = enc.finish().unwrap();
    fs::create_dir_all(e.home.join("man1")).unwrap();
    fs::write(e.home.join("man1/mytool.1.gz"), bytes).unwrap();
    e.put("man1/alias.1", ".so man1/mytool.1.gz\n");
    assert!(out(&e.run(&["mytool"])).contains("frobnicates"));
    assert!(out(&e.run(&["alias"])).contains("frobnicates"));
}

#[test]
fn list_and_apropos() {
    let e = Env::new("list");
    e.put("mytool.1", MAN_PAGE);
    e.put("other.md", "# other\n\nSomething about widgets.\n");
    // default: one line per tool
    let s = out(&e.run(&["-l"]));
    assert!(
        s.contains("mytool") && s.contains("1 doc") && s.contains("frobnicates things"),
        "{s}"
    );
    // -l -a: every file
    let s = out(&e.run(&["-l", "-a"]));
    assert!(s.contains("mytool(1)") && s.contains("other"), "{s}");
    let s = out(&e.run(&["-k", "widgets"]));
    assert!(s.contains("other") && !s.contains("mytool"), "{s}");
    assert_eq!(e.run(&["-k", "zzzzzz"]).status.code(), Some(1));
}

#[test]
fn add_copies_files_and_folders() {
    let e = Env::new("add");
    let src = e
        .home
        .join("..")
        .join(format!("winman-src-{}", std::process::id()));
    fs::create_dir_all(src.join("docs")).unwrap();
    fs::write(src.join("README.md"), "# proj\n\nproject readme\n").unwrap();
    fs::write(src.join("docs/usage.md"), "usage doc\n").unwrap();
    fs::write(src.join("junk.bin"), "x").unwrap();

    let o = e.run(&["--add", src.join("README.md").to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("--name"), "{}", err(&o));

    let o = e.run(&["--add", src.to_str().unwrap(), "--name", "proj"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(e.home.join("proj/README.md").is_file());
    assert!(e.home.join("proj/docs/usage.md").is_file());
    assert!(!e.home.join("proj/junk.bin").exists());
    assert!(out(&e.run(&["proj"])).contains("project readme"));
    let _ = fs::remove_dir_all(src);
}

#[test]
fn file_path_and_stdin() {
    let e = Env::new("direct");
    e.put("x/doc.md", "# Direct\n\nbody text\n");
    let p: &Path = &e.home.join("x/doc.md");
    assert!(out(&e.run(&[p.to_str().unwrap()])).contains("body text"));

    let mut c = e.cmd();
    let mut child = c
        .args(["-t", "html", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"<h1>T</h1><p>hello <b>there</b></p>")
        .unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(out(&o).contains("hello there"), "{}", out(&o));
}

#[test]
fn raw_and_color_flags() {
    let e = Env::new("color");
    e.put("t.md", "# Title\n");
    assert!(!out(&e.run(&["t"])).contains('\x1b'));
    let o = e
        .cmd()
        .args(["--color", "always", "t"])
        .env("WINMAN_COLORS", "truecolor")
        .output()
        .unwrap();
    assert!(
        out(&o).contains("\x1b[1;38;2;251;102;10m"),
        "fruity orange heading expected: {:?}",
        out(&o)
    );
    let o = e.run(&["--raw", "t"]);
    assert!(out(&o).contains("# Title"));
    let o = e.run(&["--theme", "nope", "t"]);
    assert_eq!(o.status.code(), Some(1));
}

#[cfg(unix)]
#[test]
fn falls_back_to_tool_help_and_import() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new("help");
    let bin = std::env::temp_dir().join(format!("winman-bin-{}", std::process::id()));
    fs::create_dir_all(&bin).unwrap();
    let tool = bin.join("zztool");
    fs::write(&tool, "#!/bin/sh\necho 'Usage: zztool [OPTIONS]'\necho\necho 'Options:'\necho '  -v, --verbose   be loud'\n").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    let o = e.cmd().env("PATH", &path).arg("zztool").output().unwrap();
    assert!(
        out(&o).contains("--verbose") && out(&o).contains("zztool --help"),
        "{}",
        out(&o)
    );
    let o = e
        .cmd()
        .env("PATH", &path)
        .args(["--no-fallback", "zztool"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));

    let o = e
        .cmd()
        .env("PATH", &path)
        .args(["--import", "zztool"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let o = e
        .cmd()
        .env("PATH", "/nonexistent")
        .args(["--no-fallback", "zztool"])
        .output()
        .unwrap();
    assert!(out(&o).contains("--verbose"), "{}", out(&o));
    let _ = fs::remove_dir_all(&bin);
}

#[test]
fn renders_its_own_man_page() {
    let e = Env::new("selfman");
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/man.1");
    let s = out(&e.run(&[p]));
    assert!(
        s.contains("MAN(1)") && s.contains("--add") && s.contains("EXIT STATUS"),
        "{s}"
    );
    assert!(
        s.contains("winman on GitHub <https://github.com/cumulus13/winman>"),
        "{s}"
    );
}

fn hub(e: &Env) {
    e.put("hub/README.md", "# Hub\n\nMain readme.\n");
    e.put("hub/api.md", "# API\n\nPOST /notify sends things.\n");
    e.put(
        "hub/architecture.md",
        "# Architecture\n\nDeduplication window.\n",
    );
    e.put("hub/configuration.md", "# Configuration\n\nconfig.yaml.\n");
}

#[test]
fn topics_open_a_single_file() {
    let e = Env::new("topics");
    hub(&e);
    let s = out(&e.run(&["hub"]));
    assert!(
        s.contains("Main readme.") && s.contains("Also in hub: api · architecture · configuration"),
        "{s}"
    );
    assert!(!s.contains("POST /notify"));
    for args in [
        &["hub", "api"][..],
        &["hub/api"],
        &["HUB", "API"],
        &["hub\\api"],
    ] {
        let s = out(&e.run(args));
        assert!(
            s.contains("POST /notify") && !s.contains("Main readme."),
            "{args:?}: {s}"
        );
    }
    assert!(out(&e.run(&["hub", "arch"])).contains("Deduplication window."));
    let s = out(&e.run(&["hub", "conf", "api"]));
    assert!(
        s.contains("config.yaml.") && s.contains("POST /notify"),
        "{s}"
    );
}

#[test]
fn unknown_and_ambiguous_topics() {
    let e = Env::new("topics-bad");
    hub(&e);
    let o = e.run(&["hub", "show", "all"]);
    assert_eq!(o.status.code(), Some(1));
    let s = err(&o);
    assert!(
        s.contains("has no topic 'show'")
            && s.contains("Topics: README, api, architecture, configuration"),
        "{s}"
    );
    let o = e.run(&["hub", "a"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("ambiguous: api, architecture"),
        "{}",
        err(&o)
    );
}

#[test]
fn two_tools_still_work_as_separate_names() {
    let e = Env::new("two");
    e.put("aa.md", "# aa\n\nfirst tool\n");
    e.put("bb.md", "# bb\n\nsecond tool\n");
    let s = out(&e.run(&["aa", "bb"]));
    assert!(s.contains("first tool") && s.contains("second tool"), "{s}");
}

#[test]
fn list_of_one_tool_and_grep() {
    let e = Env::new("grep");
    hub(&e);
    e.put("other.md", "# other\n\nnothing here\n");
    let s = out(&e.run(&["-l", "hub"]));
    assert!(
        s.contains("hub/api") && s.contains("hub/architecture") && !s.contains("other"),
        "{s}"
    );
    let s = out(&e.run(&["-K", "dedup"]));
    assert!(
        s.contains("hub/architecture")
            && s.contains("Deduplication window.")
            && !s.contains("other"),
        "{s}"
    );
    assert_eq!(e.run(&["-K", "zzzzzz"]).status.code(), Some(1));
}

#[test]
fn remove_needs_yes() {
    let e = Env::new("rm");
    hub(&e);
    let o = e.run(&["--remove", "hub"]);
    assert!(out(&o).contains("would remove") && e.home.join("hub/api.md").exists());
    let o = e.run(&["--remove", "hub", "--yes"]);
    assert!(
        o.status.success() && !e.home.join("hub").exists(),
        "{}",
        err(&o)
    );
    assert_eq!(e.run(&["--remove", "hub", "-y"]).status.code(), Some(1));
}

fn mpd(e: &Env) {
    e.put("mpd-lyrics/README.md", "# mpd-lyrics\n\nSynchronised lyrics for [MPD](https://www.musicpd.org/) in your terminal.\n");
    e.put(
        "mpd-lyrics/USAGE.md",
        "# Usage\n\nShows `fade.lines` lines around the current one.\n",
    );
    e.put(
        "mpd-lyrics/ARCHITECTURE.md",
        "# Architecture\n\nA set of small packages.\n",
    );
    e.put(
        "mpd-lyrics/TROUBLESHOOTING.md",
        "# Troubleshooting\n\nStart with:\n\n```\nmpd-lyrics -v\n```\n",
    );
    e.put(
        "mpd-lyrics/INTEGRATIONS.md",
        "# Integrations\n\n`-pipe` turns mpd-lyrics into a headless source of lines.\n",
    );
}

#[test]
fn every_file_has_its_own_label_in_listings() {
    let e = Env::new("labels");
    mpd(&e);
    let s = out(&e.run(&["-l", "mpd-lyrics"]));
    for want in [
        "mpd-lyrics ",
        "mpd-lyrics/USAGE",
        "mpd-lyrics/ARCHITECTURE",
        "mpd-lyrics/TROUBLESHOOTING",
        "mpd-lyrics/INTEGRATIONS",
    ] {
        assert!(s.contains(want), "missing {want}: {s}");
    }
    assert_eq!(s.lines().count(), 5, "{s}");
    assert!(
        s.contains("Synchronised lyrics for MPD in your terminal"),
        "{s}"
    );
    assert!(
        s.contains("Troubleshooting") && !s.contains("Start with:"),
        "{s}"
    );
    assert!(s.contains("-pipe turns mpd-lyrics"), "{s}");
    // default -l groups per tool
    let s = out(&e.run(&["-l"]));
    assert_eq!(s.lines().count(), 1, "{s}");
    assert!(s.contains("mpd-lyrics") && s.contains("5 docs"), "{s}");
}

#[test]
fn usage_topic_prints_the_usage_file() {
    let e = Env::new("usage");
    mpd(&e);
    let s = out(&e.run(&["mpd-lyrics", "usage"]));
    assert!(
        s.contains("Shows fade.lines lines around the current one."),
        "{s}"
    );
    assert!(!s.contains("Synchronised lyrics"), "{s}");
}

#[test]
fn unique_tool_prefix_and_ambiguity() {
    let e = Env::new("prefix");
    mpd(&e);
    e.put("mpv-helper.md", "# mpv-helper\n\nhelper text\n");
    let s = out(&e.run(&["mpd"]));
    assert!(
        s.contains("(mpd → mpd-lyrics)") && s.contains("Synchronised lyrics"),
        "{s}"
    );
    let o = e.run(&["--no-fallback", "mp"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("ambiguous: mpd-lyrics, mpv-helper"),
        "{}",
        err(&o)
    );
    // a section filter never triggers prefix guessing (and must not loop)
    assert_eq!(e.run(&["--no-fallback", "3", "mpd"]).status.code(), Some(1));
}

#[test]
fn names_for_completion() {
    let e = Env::new("names");
    mpd(&e);
    e.put("tmux.1", MAN_PAGE);
    let s = out(&e.run(&["--names"]));
    assert_eq!(
        s.lines().collect::<Vec<_>>(),
        vec!["mpd-lyrics", "tmux"],
        "{s}"
    );
    let s = out(&e.run(&["--names", "mpd-lyrics"]));
    assert!(
        s.lines().any(|l| l == "usage") && s.lines().any(|l| l == "readme"),
        "{s}"
    );
    let s = out(&e.run(&["--completions", "bash"]));
    assert!(s.contains("complete -F _winman_man man"), "{s}");
    assert!(out(&e.run(&["--completions", "fish"])).contains("complete -c man"));
    assert_eq!(e.run(&["--completions", "nope"]).status.code(), Some(1));
}

#[test]
fn description_cache_is_written_and_reused() {
    let e = Env::new("cache");
    mpd(&e);
    assert!(out(&e.run(&["-l", "-a"])).contains("mpd-lyrics/USAGE"));
    let cache = e.root.join("cache/desc.tsv");
    let first = fs::read_to_string(&cache).expect("cache written");
    assert!(
        first.starts_with("winman-desc-v2\n") && first.contains("USAGE.md"),
        "{first}"
    );
    // a changed file is re-described, an untouched one is served from the cache
    e.put(
        "mpd-lyrics/USAGE.md",
        "# Usage\n\nCompletely different words here for the description.\n",
    );
    let s = out(&e.run(&["-l", "-a"]));
    assert!(s.contains("Completely different words"), "{s}");
}

#[test]
fn doctor_and_pager_none() {
    let e = Env::new("doctor");
    mpd(&e);
    let s = out(&e.run(&["--doctor"]));
    assert!(
        s.contains(&format!("winman {}", env!("CARGO_PKG_VERSION")))
            && s.contains("5 files, 1 tools"),
        "{s}"
    );
    let o = e
        .cmd()
        .args(["--no-pager", "mpd-lyrics", "usage"])
        .env("MAN_PAGER", "none")
        .output()
        .unwrap();
    assert!(out(&o).contains("fade.lines"));
}

#[test]
fn help_shows_the_author() {
    let e = Env::new("author");
    let s = out(&e.run(&["--help"]));
    assert!(s.contains("Hadi Cahyadi <cumulus13@gmail.com>"), "{s}");
}
