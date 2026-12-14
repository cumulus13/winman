//! man — a `man` for Windows (and everywhere else).

mod about;
mod cache;
mod config;
mod helpcap;
mod index;
mod manage;
mod pager;
mod picker;
mod render;
mod viewer;
#[cfg(feature = "web")]
mod web;

use clap::{CommandFactory, Parser, ValueEnum};
use clap_color_help::default_styles;
use clap_version_flag::colorful_version;
use index::{Doc, Format, Topic};
use render::theme::{self, Theme};
use render::{ColorMode, Line, Span};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, ValueEnum, Debug, PartialEq, Eq)]
enum ColorChoice {
    Auto,
    Always,
    Never,
}

const AFTER_HELP: &str = "\
OPENING ONE FILE OF A TOOL
  man gntp-hub              the tool's main doc (README), with the other topics listed
  man gntp-hub api          one topic (file name, unique prefix ok: `man gntp-hub arch`)
  man gntp-hub/api          same thing
  man -l gntp-hub           list every doc of the tool        man -a gntp-hub   show them all

SEARCHING
  man -k WORD               in names and one-line descriptions
  man -K REGEX              inside the text of every doc
  man gntp-hub api -s REGEX open at the first match.  In the pager: /  ?  n  N  (h = all keys)

DOCS FOLDER
  Put docs in one folder (see `man --paths`). No fixed structure is required:
    mytool.1  mytool.md  mytool.html  mytool.txt  mytool.1.gz   -> matched by file name
    mytool/README.md  mytool/usage.md  mytool/anything.md       -> matched by folder name
    man1/mytool.1                                                -> section from folder

ENVIRONMENT
  WINMAN_HOME    primary docs folder (target of --add)
  WINMAN_PATH    extra docs folders to search (';' on Windows, ':' elsewhere)
  WINMAN_THEME   default theme (see --themes)         MAN_PAGER / PAGER   external pager
  MANWIDTH       output width                         NO_COLOR            disable colour
  WINMAN_COLORS  truecolor | 256 | none

AUTHOR
  Hadi Cahyadi <cumulus13@gmail.com>  ·  https://github.com/cumulus13/winman";

#[derive(Parser, Debug)]
#[command(
    name = "man",
    version,
    about = "man for Windows (and everywhere): find and view man pages, Markdown, HTML and text docs from one folder",
    after_help = AFTER_HELP,
    arg_required_else_help = false,
    styles = default_styles()
)]
struct Cli {
    /// [SECTION] NAME [TOPIC]...  — a tool name (+ topic), TOOL/TOPIC, a path to a doc file, or `-` for stdin
    #[arg(value_name = "NAME")]
    args: Vec<String>,

    /// Search names and descriptions for KEYWORD
    #[arg(short = 'k', long = "apropos", value_name = "KEYWORD")]
    apropos: Option<String>,

    /// Search the text of every doc for REGEX
    #[arg(short = 'K', long = "grep", value_name = "REGEX")]
    grep: Option<String>,

    /// Open the pager at the first match of REGEX (smart-case)
    #[arg(short = 's', long = "search", value_name = "REGEX")]
    search: Option<String>,

    /// List tools with doc counts (with -a: every file; with NAME: the files of NAME)
    #[arg(short = 'l', long = "list")]
    list: bool,

    /// Interactive picker: type to filter, Enter to open (also the default for a bare `man` in a terminal)
    #[arg(short = 'i', long = "pick")]
    pick: bool,

    /// Print tool names (or the topics of NAME) one per line, for shell completion
    #[arg(long)]
    names: bool,

    /// Print a completion script: bash, zsh or fish
    #[arg(long, value_name = "SHELL")]
    completions: Option<String>,

    /// Serve the docs as a local website (search, dark/light theme, mermaid diagrams, TOC)
    #[arg(long)]
    web: bool,

    /// Port for --web (the next free port is used if busy)
    #[arg(long, value_name = "PORT", default_value_t = 7878)]
    port: u16,

    /// Address for --web (default: loopback only)
    #[arg(long, value_name = "ADDR", default_value = "127.0.0.1")]
    host: String,

    /// Do not open a browser for --web
    #[arg(long)]
    no_open: bool,

    /// Print diagnostics (terminal, colours, pager, folders) for bug reports
    #[arg(long)]
    doctor: bool,

    /// After quitting the pager, leave the document on screen (like `less -X`)
    #[arg(long, env = "WINMAN_KEEP")]
    keep: bool,

    /// Print the path(s) of matching docs instead of showing them
    #[arg(short = 'w', long = "where")]
    where_: bool,

    /// Show all matching docs, not just the best one
    #[arg(short = 'a', long)]
    all: bool,

    /// Copy files or folders into the docs folder
    #[arg(long, value_name = "PATH", num_args = 1..)]
    add: Vec<PathBuf>,

    /// Tool name to file --add'ed docs under (creates <docs>/NAME/)
    #[arg(long, value_name = "NAME")]
    name: Option<String>,

    /// Run `TOOL --help` and save the output as a doc
    #[arg(long, value_name = "TOOL", num_args = 1..)]
    import: Vec<String>,

    /// Delete a tool's docs from the primary folder (dry run unless --yes)
    #[arg(long, value_name = "NAME", num_args = 1..)]
    remove: Vec<String>,

    /// Confirm --remove
    #[arg(short = 'y', long)]
    yes: bool,

    /// Create the docs folder and print its path
    #[arg(long)]
    init: bool,

    /// Print the folders that are searched
    #[arg(long)]
    paths: bool,

    /// Force the input format for files/stdin: man, md, html, text, help
    #[arg(short = 't', long = "type", value_name = "FORMAT")]
    ftype: Option<String>,

    /// Colour theme
    #[arg(
        short = 'T',
        long,
        value_name = "NAME",
        env = "WINMAN_THEME",
        default_value = "fruity"
    )]
    theme: String,

    /// List available themes
    #[arg(long)]
    themes: bool,

    /// When to use colour
    #[arg(long, value_enum, default_value = "auto")]
    color: ColorChoice,

    /// Output width in columns
    #[arg(short = 'W', long, value_name = "COLS", env = "MANWIDTH")]
    width: Option<usize>,

    /// Pager command
    #[arg(short = 'P', long, value_name = "CMD", env = "MAN_PAGER")]
    pager: Option<String>,

    /// Never use a pager
    #[arg(long)]
    no_pager: bool,

    /// Print the file unrendered
    #[arg(short = 'r', long)]
    raw: bool,

    /// Do not fall back to running `TOOL --help`
    #[arg(long)]
    no_fallback: bool,
}

fn color_depth() -> ColorMode {
    match std::env::var("WINMAN_COLORS")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "none" | "0" | "off" => return ColorMode::None,
        "256" | "ansi256" => return ColorMode::Ansi256,
        "truecolor" | "24bit" => return ColorMode::TrueColor,
        _ => {}
    }
    if let Ok(v) = std::env::var("COLORTERM") {
        if v.contains("truecolor") || v.contains("24bit") {
            return ColorMode::TrueColor;
        }
    }
    if cfg!(windows) || std::env::var_os("WT_SESSION").is_some() {
        return ColorMode::TrueColor;
    }
    ColorMode::Ansi256
}

fn color_mode(choice: ColorChoice, tty: bool) -> ColorMode {
    match choice {
        ColorChoice::Never => ColorMode::None,
        ColorChoice::Always => color_depth(),
        ColorChoice::Auto => {
            let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
            let dumb = std::env::var("TERM").is_ok_and(|t| t == "dumb");
            if no_color || dumb || !tty {
                ColorMode::None
            } else {
                color_depth()
            }
        }
    }
}

fn render_text(fmt: Format, text: &str, th: &Theme, width: usize) -> Vec<Line> {
    match fmt {
        Format::Man => render::roff::render(text, th, width),
        Format::Markdown => render::markdown::render(text, th, width),
        Format::Html => render::html::render(text, th, width),
        Format::Help => render::plain::render_help(text, th, width),
        Format::Text => {
            if render::roff::looks_like_roff(text) {
                render::roff::render(text, th, width)
            } else {
                render::plain::render(text, th, width)
            }
        }
    }
}

/// Output pieces that are laid out at render time (so the pager can re-wrap on resize).
enum Item {
    Doc {
        fmt: Format,
        text: String,
        raw: bool,
    },
    Help(String),
    Sep(String),
    Note(String),
    Blank,
    Static(Vec<Line>),
}

fn separator(th: &Theme, label: &str, width: usize) -> Line {
    let text = format!("── {label} ");
    let pad = width.saturating_sub(render::text_width(&text)).min(200);
    vec![Span::new(format!("{text}{}", "─".repeat(pad)), th.dim)]
}

fn build_items(items: &[Item], th: &Theme, width: usize) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for it in items {
        match it {
            Item::Doc { fmt, text, raw } => {
                if *raw {
                    out.extend(text.lines().map(|l| vec![Span::plain(l.to_string())]));
                } else {
                    out.extend(render_text(*fmt, text, th, width));
                }
            }
            Item::Help(t) => out.extend(render::plain::render_help(t, th, width)),
            Item::Sep(l) => out.push(separator(th, l, width)),
            Item::Note(n) => out.push(vec![Span::new(n.clone(), th.dim)]),
            Item::Blank => out.push(Vec::new()),
            Item::Static(l) => out.extend(l.iter().cloned()),
        }
    }
    out
}

fn listing(th: &Theme, found: &[&Doc]) -> Vec<Line> {
    let label_of = |d: &Doc| d.label.clone();
    let sec_len = |d: &Doc| d.section.as_ref().map_or(0, |s| s.len() + 2);
    let namew = found
        .iter()
        .map(|d| label_of(d).chars().count() + sec_len(d))
        .max()
        .unwrap_or(8)
        .min(44);
    found
        .iter()
        .map(|d| {
            let nm = label_of(d);
            let sec = d
                .section
                .as_ref()
                .map(|s| format!("({s})"))
                .unwrap_or_default();
            let pad = namew.saturating_sub(nm.chars().count() + sec.len());
            vec![
                Span::new(nm, th.flag),
                Span::new(sec, th.dim),
                Span::plain(" ".repeat(pad + 2)),
                Span::new(format!("{:<5}", d.format.label()), th.arg),
                Span::plain("  "),
                Span::new(index::describe(d), th.text),
            ]
        })
        .collect()
}

fn tools_listing(th: &Theme, docs: &[Doc]) -> Vec<Line> {
    let tools = index::tools(docs);
    let namew = tools
        .iter()
        .map(|t| t.key.chars().count())
        .max()
        .unwrap_or(8)
        .clamp(8, 36);
    tools
        .iter()
        .map(|t| {
            let pad = namew.saturating_sub(t.key.chars().count());
            let n = if t.count == 1 {
                "1 doc".to_string()
            } else {
                format!("{} docs", t.count)
            };
            vec![
                Span::new(t.key.clone(), th.flag),
                Span::plain(" ".repeat(pad + 2)),
                Span::new(format!("{n:<8}"), th.dim),
                Span::new(format!("{:<5}", t.best.format.label()), th.arg),
                Span::plain("  "),
                Span::new(index::describe(t.best), th.text),
            ]
        })
        .collect()
}

fn doctor(roots: &[PathBuf], primary: &Path) {
    use crossterm::terminal;
    println!(
        "winman {}  ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("stdin tty : {}", std::io::stdin().is_terminal());
    println!("stdout tty: {}", std::io::stdout().is_terminal());
    println!("size      : {:?}", terminal::size().ok());
    println!(
        "color     : {:?} (NO_COLOR={:?} TERM={:?} COLORTERM={:?} WT_SESSION={})",
        color_depth(),
        std::env::var("NO_COLOR").ok(),
        std::env::var("TERM").ok(),
        std::env::var("COLORTERM").ok(),
        std::env::var_os("WT_SESSION").is_some()
    );
    println!(
        "pager env : MAN_PAGER={:?} PAGER={:?}",
        std::env::var("MAN_PAGER").ok(),
        std::env::var("PAGER").ok()
    );
    match terminal::enable_raw_mode() {
        Ok(()) => {
            let _ = terminal::disable_raw_mode();
            println!("raw mode  : ok (built-in pager/picker should work)");
        }
        Err(e) => {
            println!("raw mode  : FAILED ({e}) -> built-in pager/picker fall back to plain output")
        }
    }
    let docs = index::scan(roots);
    println!(
        "docs      : {} files, {} tools",
        docs.len(),
        index::tools(&docs).len()
    );
    for r in roots {
        println!(
            "  {}{}{}",
            r.display(),
            if r == primary { "  (primary)" } else { "" },
            if r.is_dir() { "" } else { "  [missing]" }
        );
    }
    println!("cache     : {:?}", cache::file());
}

const BASH_COMPLETION: &str = r#"_winman_man() {
  local cur="${COMP_WORDS[COMP_CWORD]}" i first=""
  if [[ "$cur" == -* ]]; then
    COMPREPLY=($(compgen -W "--add --all --apropos --color --completions --doctor --grep --help --import --init --keep --list --name --names --no-fallback --no-pager --pager --paths --pick --raw --remove --search --theme --themes --type --version --where --width --yes" -- "$cur"))
    return
  fi
  for ((i=1; i<COMP_CWORD; i++)); do
    [[ "${COMP_WORDS[i]}" != -* ]] && { first="${COMP_WORDS[i]}"; break; }
  done
  if [[ -z "$first" ]]; then
    COMPREPLY=($(compgen -W "$(man --names 2>/dev/null)" -- "$cur"))
  else
    COMPREPLY=($(compgen -W "$(man --names "$first" 2>/dev/null)" -- "$cur"))
  fi
}
complete -F _winman_man man
"#;

const ZSH_COMPLETION: &str = r#"#compdef man
_winman_man() {
  local -a words_list
  if [[ $CURRENT -eq 2 ]]; then
    words_list=(${(f)"$(man --names 2>/dev/null)"})
  else
    words_list=(${(f)"$(man --names ${words[2]} 2>/dev/null)"})
  fi
  _describe 'doc' words_list
}
compdef _winman_man man
"#;

const FISH_COMPLETION: &str = r#"function __winman_names
    set -l toks (commandline -opc)
    if test (count $toks) -le 1
        man --names 2>/dev/null
    else
        man --names $toks[2] 2>/dev/null
    end
end
complete -c man -f -a '(__winman_names)'
"#;

fn grep_docs(docs: &[Doc], pat: &str, th: &Theme) -> (Vec<Line>, usize) {
    let re = viewer::build_regex(pat);
    let mut sorted: Vec<&Doc> = docs.iter().collect();
    sorted.sort_by_key(|d| (d.label.clone(), d.path.clone()));
    let mut out: Vec<Line> = Vec::new();
    let mut ndocs = 0;
    for d in sorted {
        let Ok(text) = index::load(d) else { continue };
        let lines = render_text(d.format, &text, th, 100);
        let plain: Vec<String> = lines.iter().map(viewer::plain_of).collect();
        let hits = viewer::find_hits(&plain, &re);
        if hits.is_empty() {
            continue;
        }
        ndocs += 1;
        let sec = d
            .section
            .as_ref()
            .map(|s| format!("({s})"))
            .unwrap_or_default();
        out.push(vec![
            Span::new(d.label.clone(), th.flag),
            Span::new(sec, th.dim),
            Span::plain("  "),
            Span::new(d.format.label(), th.arg),
            Span::plain("  "),
            Span::new(d.path.display().to_string(), th.dim),
        ]);
        for &h in hits.iter().take(3) {
            let t = plain[h].trim();
            let t: String = t.chars().take(110).collect();
            let line = vec![
                Span::new(format!("  {:>4}: ", h + 1), th.dim),
                Span::new(t, th.text),
            ];
            out.push(viewer::highlight_line(
                &line,
                &re,
                true,
                ColorMode::TrueColor,
            ));
        }
        if hits.len() > 3 {
            out.push(vec![Span::new(
                format!("        … {} more", hits.len() - 3),
                th.dim,
            )]);
        }
        out.push(Vec::new());
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    (out, ndocs)
}

fn classify_loose(p: &Path) -> (Format, bool) {
    match index::classify(p) {
        Some((_, _, f, gz)) => (f, gz),
        None => (Format::Text, false),
    }
}

struct Run<'a> {
    cli: &'a Cli,
    docs: &'a [Doc],
    primary: &'a Path,
    items: Vec<Item>,
    code: i32,
    where_out: Vec<String>,
    multi: bool,
    forced: Option<Format>,
}

impl Run<'_> {
    fn show_docs(&mut self, tool: &str, shown: &[&Doc], rest: &[&Doc]) {
        for d in shown {
            let text = match index::load(d) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("man: {e}");
                    self.code = 1;
                    continue;
                }
            };
            if self.multi || self.cli.all || !self.items.is_empty() {
                self.items.push(Item::Sep(d.path.display().to_string()));
            }
            self.items.push(Item::Doc {
                fmt: self.forced.unwrap_or(d.format),
                text,
                raw: self.cli.raw,
            });
        }
        if !rest.is_empty() && !self.cli.raw {
            let tool = shown
                .first()
                .map_or_else(|| tool.to_string(), |d| index::display_name(d));
            let tool = tool.as_str();
            let shown_names: Vec<String> = shown
                .iter()
                .map(|d| index::topic_label(d).to_ascii_lowercase())
                .collect();
            let names: Vec<String> = index::topic_names(rest)
                .into_iter()
                .filter(|n| !shown_names.contains(&n.to_ascii_lowercase()))
                .collect();
            if !names.is_empty() {
                self.items.push(Item::Blank);
                self.items
                    .push(Item::Note(format!("Also in {tool}: {}", names.join(" · "))));
                self.items.push(Item::Note(format!("  man {tool} <topic> opens one · man -a {tool} shows all · man -l {tool} lists paths")));
            }
        }
    }

    fn not_found(&mut self, name: &str, section: Option<&str>) {
        if !self.cli.no_fallback && section.is_none() {
            if let Some((text, cmd)) = helpcap::capture_help(name) {
                if self.multi || !self.items.is_empty() {
                    self.items.push(Item::Sep(name.to_string()));
                }
                self.items.push(Item::Help(text));
                self.items.push(Item::Blank);
                self.items.push(Item::Note(format!(
                    "(no doc found; showing output of `{cmd}` — save it with: man --import {name})"
                )));
                return;
            }
        }
        self.code = 1;
        let mut msg = match section {
            Some(s) => format!("man: no manual entry for '{name}' in section {s}"),
            None => format!("man: no manual entry for '{name}'"),
        };
        let sug = index::suggest(self.docs, name);
        if !sug.is_empty() {
            msg.push_str(&format!("\n     did you mean: {}?", sug.join(", ")));
        }
        msg.push_str(&format!(
            "\n     add docs: man --add FILE-OR-FOLDER --name {name}   (folder: {})",
            self.primary.display()
        ));
        eprintln!("{msg}");
    }

    fn plain_name(&mut self, name: &str, section: Option<&str>) {
        let mut hits = index::find(self.docs, name, section);
        let mut tool = name.to_string();
        if hits.is_empty() && section.is_none() {
            match index::prefix_tools(self.docs, name).as_slice() {
                [only] => {
                    hits = index::find(self.docs, only, None);
                    tool = only.clone();
                    if !self.cli.where_ {
                        self.items.push(Item::Note(format!("({name} → {only})")));
                    }
                }
                [] => {}
                many => {
                    self.code = 1;
                    eprintln!("man: '{name}' is ambiguous: {}", many.join(", "));
                    return;
                }
            }
        }
        if self.cli.where_ {
            if hits.is_empty() {
                self.code = 1;
            }
            self.where_out
                .extend(hits.iter().map(|d| d.path.display().to_string()));
            return;
        }
        if hits.is_empty() {
            self.not_found(name, section);
            return;
        }
        if self.cli.all {
            self.show_docs(&tool, &hits, &[]);
        } else {
            self.show_docs(&tool, &hits[..1], &hits[1..]);
        }
    }

    fn topic(&mut self, tool: &str, tool_hits: &[&Doc], t: &str, section: Option<&str>) {
        match index::topic(tool_hits, t) {
            Topic::Found(v) => {
                if self.cli.where_ {
                    self.where_out
                        .extend(v.iter().map(|d| d.path.display().to_string()));
                } else if self.cli.all {
                    self.show_docs(tool, &v, &[]);
                } else {
                    self.show_docs(tool, &v[..1], &[]);
                }
            }
            Topic::Ambiguous(v) => {
                self.code = 1;
                eprintln!(
                    "man: topic '{t}' of '{tool}' is ambiguous: {}",
                    index::topic_names(&v).join(", ")
                );
            }
            Topic::NotFound => {
                if !index::find(self.docs, t, section).is_empty() {
                    self.plain_name(t, section);
                } else {
                    self.code = 1;
                    eprintln!(
                        "man: '{tool}' has no topic '{t}'. Topics: {}",
                        index::topic_names(tool_hits).join(", ")
                    );
                }
            }
        }
    }
}

fn run() -> Result<i32, String> {
    let cli = Cli::parse();
    let _ = enable_ansi_support::enable_ansi_support();
    let roots = config::roots();
    let primary = config::primary_dir();

    if cli.themes {
        for n in theme::NAMES {
            println!("{n}{}", if n == "fruity" { " (default)" } else { "" });
        }
        return Ok(0);
    }
    if cli.paths {
        for (i, r) in roots.iter().enumerate() {
            println!(
                "{}{}{}",
                r.display(),
                if i == 0 {
                    "  (primary, --add target)"
                } else {
                    ""
                },
                if r.is_dir() { "" } else { "  [missing]" }
            );
        }
        return Ok(0);
    }
    if cli.init {
        manage::init(&primary)?;
        println!("{}", primary.display());
        return Ok(0);
    }
    if !cli.add.is_empty() {
        manage::init(&primary)?;
        return Ok(i32::from(
            manage::add(&cli.add, cli.name.as_deref(), &primary) > 0,
        ));
    }
    if !cli.import.is_empty() {
        manage::init(&primary)?;
        return Ok(i32::from(manage::import(&cli.import, &primary) > 0));
    }
    if !cli.remove.is_empty() {
        return Ok(i32::from(
            manage::remove(&cli.remove, &primary, cli.yes) > 0,
        ));
    }

    if cli.web {
        #[cfg(feature = "web")]
        {
            return web::serve(web::Options {
                host: cli.host.clone(),
                port: cli.port,
                open: !cli.no_open,
                roots: roots.clone(),
                target: cli.args.clone(),
            })
            .map(|()| 0);
        }
        #[cfg(not(feature = "web"))]
        {
            return Err(
                "this build has no web support (rebuild with the default `web` feature)"
                    .to_string(),
            );
        }
    }
    if cli.doctor {
        doctor(&roots, &primary);
        return Ok(0);
    }
    if let Some(sh) = &cli.completions {
        let script = match sh.to_ascii_lowercase().as_str() {
            "bash" => BASH_COMPLETION,
            "zsh" => ZSH_COMPLETION,
            "fish" => FISH_COMPLETION,
            other => return Err(format!("unknown shell '{other}' (bash, zsh, fish)")),
        };
        print!("{script}");
        return Ok(0);
    }
    if cli.names {
        let docs = index::scan(&roots);
        match cli.args.first() {
            None => {
                for t in index::tools(&docs) {
                    println!("{}", t.key);
                }
            }
            Some(tool) => {
                let hits = index::find(&docs, tool, None);
                // lower-case stems: topic lookup is case-insensitive and shells match prefixes
                let mut seen: Vec<String> = Vec::new();
                for d in &hits {
                    if !seen.contains(&d.stem) {
                        seen.push(d.stem.clone());
                        println!("{}", d.stem);
                    }
                }
            }
        }
        return Ok(0);
    }

    let th = theme::by_name(&cli.theme).ok_or_else(|| {
        format!(
            "unknown theme '{}' (try: {})",
            cli.theme,
            theme::NAMES.join(", ")
        )
    })?;
    let stdout_tty = std::io::stdout().is_terminal();
    let mode = color_mode(cli.color, stdout_tty);
    let (tw, rows) = if stdout_tty {
        crossterm::terminal::size()
            .map(|(c, r)| (c as usize, r as usize))
            .unwrap_or((80, 24))
    } else {
        (80, 24)
    };
    let width_for = |cols: usize| cli.width.unwrap_or_else(|| cols.min(100)).max(30);

    let output = |items: &[Item], title: &str, pattern: Option<String>| -> Result<(), String> {
        let render = |cols: usize| build_items(items, &th, width_for(cols));
        if stdout_tty && !cli.no_pager {
            let opts = pager::Opts {
                title: title.to_string(),
                pattern,
                external: cli.pager.clone().or_else(|| std::env::var("PAGER").ok()),
                keep: cli.keep,
            };
            pager::show(&render, mode, tw, rows, &opts).map_err(|e| e.to_string())
        } else {
            pager::print_all(&render::to_ansi(&render(tw), mode)).map_err(|e| e.to_string())
        }
    };

    let docs = index::scan(&roots);

    if cli.grep.is_some() || cli.apropos.is_some() || cli.list {
        if let Some(pat) = &cli.grep {
            let (lines, n) = grep_docs(&docs, pat, &th);
            if n == 0 {
                eprintln!("man: no doc text matches '{pat}'");
                return Ok(1);
            }
            output(&[Item::Static(lines)], "grep", None)?;
            return Ok(0);
        }
        // `man -l` (no name, no -a): one line per tool
        if cli.list && cli.apropos.is_none() && cli.args.is_empty() && !cli.all {
            if docs.is_empty() {
                eprintln!("man: no docs yet. Folder: {}\n     add some: man --add FILE-OR-FOLDER [--name TOOL]", primary.display());
                return Ok(1);
            }
            output(&[Item::Static(tools_listing(&th, &docs))], "tools", None)?;
            return Ok(0);
        }
        let found: Vec<&Doc> = if let Some(k) = &cli.apropos {
            index::search(&docs, k)
        } else if !cli.args.is_empty() {
            let mut v: Vec<&Doc> = Vec::new();
            for a in &cli.args {
                let mut hits = index::find(&docs, a, None);
                if hits.is_empty() {
                    if let [only] = index::prefix_tools(&docs, a).as_slice() {
                        hits = index::find(&docs, only, None);
                    }
                }
                for d in hits {
                    if !v.iter().any(|x| x.path == d.path) {
                        v.push(d);
                    }
                }
            }
            v.sort_by_key(|d| (d.label.clone(), d.path.clone()));
            v
        } else {
            let mut v: Vec<&Doc> = docs.iter().collect();
            v.sort_by_key(|d| (d.label.clone(), d.path.clone()));
            v
        };
        if found.is_empty() {
            if let Some(k) = &cli.apropos {
                eprintln!("man: nothing appropriate for '{k}'");
            } else if !cli.args.is_empty() {
                eprintln!("man: no docs match '{}'", cli.args.join(" "));
            } else {
                eprintln!("man: no docs yet. Folder: {}\n     add some: man --add FILE-OR-FOLDER [--name TOOL]", primary.display());
            }
            return Ok(1);
        }
        output(&[Item::Static(listing(&th, &found))], "list", None)?;
        return Ok(0);
    }

    if cli.pick
        || (cli.args.is_empty() && std::io::stdin().is_terminal() && stdout_tty && !cli.no_pager)
    {
        if docs.is_empty() {
            eprintln!("man: no docs yet. Folder: {}\n     add some: man --add FILE-OR-FOLDER [--name TOOL]", primary.display());
            return Ok(1);
        }
        let mut order: Vec<&Doc> = docs.iter().collect();
        order.sort_by_key(|d| (d.label.to_ascii_lowercase(), d.path.clone()));
        let entries: Vec<picker::Entry> = order
            .iter()
            .map(|d| picker::Entry::new(d.label.clone(), d.format.label(), index::describe(d)))
            .collect();
        let query = cli.args.join(" ");
        let picked = picker::run(entries, th.clone(), mode, &query)
            .map_err(|e| format!("picker: {e} (try `man --doctor`)"))?;
        let Some(i) = picked else { return Ok(0) };
        let d = order[i];
        let text = index::load(d)?;
        let items = [Item::Doc {
            fmt: d.format,
            text,
            raw: cli.raw,
        }];
        output(&items, &d.label, cli.search.clone())?;
        return Ok(0);
    }

    if cli.args.is_empty() {
        let mut c = Cli::command();
        let _ = c.print_help();
        eprintln!();
        return Ok(2);
    }

    let forced = match &cli.ftype {
        Some(f) => Some(
            Format::parse(f)
                .ok_or_else(|| format!("unknown --type '{f}' (man, md, html, text, help)"))?,
        ),
        None => None,
    };
    if cli.args.len() == 1 {
        let a = &cli.args[0];
        if a == "-" {
            let mut buf = Vec::new();
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            let text = index::decode_text(&buf)?;
            let items = [Item::Doc {
                fmt: forced.unwrap_or(Format::Text),
                text,
                raw: cli.raw,
            }];
            output(&items, "stdin", cli.search.clone())?;
            return Ok(0);
        }
        let p = Path::new(a);
        if (a.contains('/') || a.contains('\\') || a.contains('.')) && p.is_file() {
            let (fmt, gz) = classify_loose(p);
            if cli.where_ {
                println!("{}", p.display());
                return Ok(0);
            }
            let text = index::read_file(p, gz)?;
            let items = [Item::Doc {
                fmt: forced.unwrap_or(fmt),
                text,
                raw: cli.raw,
            }];
            output(&items, a, cli.search.clone())?;
            return Ok(0);
        }
    }

    let (section, mut names): (Option<String>, Vec<String>) =
        if cli.args.len() >= 2 && index::is_section(&cli.args[0]) {
            (Some(cli.args[0].clone()), cli.args[1..].to_vec())
        } else {
            (None, cli.args.clone())
        };
    // `tool/topic` (either slash)
    if names.len() == 1 && (names[0].contains('/') || names[0].contains('\\')) {
        let parts: Vec<String> = names[0]
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if parts.len() >= 2 {
            names = parts;
        }
    }
    if names.len() > 1 {
        let joined = names.join("-");
        if !index::find(&docs, &joined, section.as_deref()).is_empty() {
            names = vec![joined];
        }
    }

    let mut r = Run {
        cli: &cli,
        docs: &docs,
        primary: &primary,
        items: Vec::new(),
        code: 0,
        where_out: Vec::new(),
        multi: false,
        forced,
    };
    let first_hits = index::find(&docs, &names[0], section.as_deref());
    let topic_mode = names.len() > 1
        && !first_hits.is_empty()
        && (!matches!(index::topic(&first_hits, &names[1]), Topic::NotFound)
            || index::find(&docs, &names[1], section.as_deref()).is_empty());
    if topic_mode {
        r.multi = names.len() > 2;
        for t in &names[1..] {
            r.topic(&names[0], &first_hits, t, section.as_deref());
        }
    } else {
        r.multi = names.len() > 1;
        for n in &names {
            r.plain_name(n, section.as_deref());
        }
    }

    if cli.where_ {
        for p in &r.where_out {
            println!("{p}");
        }
        return Ok(r.code);
    }
    if !r.items.is_empty() {
        let title = names.join(" ");
        let items = std::mem::take(&mut r.items);
        output(&items, &title, cli.search.clone())?;
    }
    Ok(r.code)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && (args[1] == "-V" || args[1] == "--version") {
        let version = colorful_version!();
        version.print_and_exit();
    }
    let code = match run() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("man: {e}");
            1
        }
    };
    cache::save();
    std::process::exit(code);
}
