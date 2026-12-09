//! man — a `man` for Windows (and everywhere else).

mod config;
mod helpcap;
mod index;
mod manage;
mod pager;
mod render;

use clap::{CommandFactory, Parser, ValueEnum};
use clap_color_help::default_styles;
use clap_version_flag::colorful_version;
use index::{Doc, Format};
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
DOCS FOLDER
  Put docs in one folder (see `man --paths`). No fixed structure is required:
    mytool.1  mytool.md  mytool.html  mytool.txt  mytool.1.gz   -> matched by file name
    mytool/README.md  mytool/usage.md  mytool/anything.md       -> matched by folder name
    man1/mytool.1                                                -> section from folder
  Matching is case-insensitive; `.exe` on the name is ignored.

ENVIRONMENT
  WINMAN_HOME    primary docs folder (target of --add)
  WINMAN_PATH    extra docs folders to search (';' on Windows, ':' elsewhere)
  WINMAN_THEME   default theme (see --themes)         MAN_PAGER / PAGER   external pager
  MANWIDTH       output width                         NO_COLOR            disable colour
  WINMAN_COLORS  truecolor | 256 | none";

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
    /// [SECTION] NAME...  — a tool name, or a path to a doc file, or `-` for stdin
    #[arg(value_name = "NAME")]
    args: Vec<String>,

    /// Search names and descriptions for KEYWORD
    #[arg(short = 'k', long = "apropos", value_name = "KEYWORD")]
    apropos: Option<String>,

    /// List every doc found
    #[arg(short = 'l', long = "list")]
    list: bool,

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

fn is_section_arg(s: &str) -> bool {
    index::is_section(s)
}

fn separator(th: &Theme, label: &str, width: usize) -> Line {
    let text = format!("── {label} ");
    let pad = width.saturating_sub(render::text_width(&text)).min(200);
    vec![Span::new(format!("{text}{}", "─".repeat(pad)), th.dim)]
}

fn dim_note(th: &Theme, s: String) -> Line {
    vec![Span::new(s, th.dim)]
}

struct Ctx {
    th: Theme,
    width: usize,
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

    let th = theme::by_name(&cli.theme).ok_or_else(|| {
        format!(
            "unknown theme '{}' (try: {})",
            cli.theme,
            theme::NAMES.join(", ")
        )
    })?;
    let stdout_tty = std::io::stdout().is_terminal();
    let mode = color_mode(cli.color, stdout_tty);
    let (tw, th_rows) = if stdout_tty {
        crossterm::terminal::size()
            .map(|(c, r)| (c as usize, r as usize))
            .unwrap_or((80, 24))
    } else {
        (80, 24)
    };
    let width = cli.width.unwrap_or_else(|| tw.min(100)).max(30);
    let ctx = Ctx { th, width };

    let finish = |lines: Vec<Line>| -> Result<(), String> {
        let text = render::to_ansi(&lines, mode);
        let use_pager = stdout_tty && !cli.no_pager;
        let res = if use_pager {
            let p = cli.pager.clone().or_else(|| std::env::var("PAGER").ok());
            pager::show(&text, th_rows, p.as_deref())
        } else {
            pager::print_all(&text)
        };
        res.map_err(|e| e.to_string())
    };

    let docs = index::scan(&roots);

    if cli.list || cli.apropos.is_some() {
        let found: Vec<&Doc> = match &cli.apropos {
            Some(k) => index::search(&docs, k),
            None => {
                let mut v: Vec<&Doc> = docs.iter().collect();
                v.sort_by_key(|d| (index::display_name(d), d.path.clone()));
                v
            }
        };
        if found.is_empty() {
            if cli.apropos.is_some() {
                eprintln!(
                    "man: nothing appropriate for '{}'",
                    cli.apropos.unwrap_or_default()
                );
            } else {
                eprintln!("man: no docs yet. Folder: {}\n     add some: man --add FILE-OR-FOLDER [--name TOOL]", primary.display());
            }
            return Ok(1);
        }
        let namew = found
            .iter()
            .map(|d| {
                index::display_name(d).chars().count()
                    + d.section.as_ref().map_or(0, |s| s.len() + 2)
            })
            .max()
            .unwrap_or(8)
            .min(32);
        let lines: Vec<Line> = found
            .iter()
            .map(|d| {
                let nm = index::display_name(d);
                let sec = d
                    .section
                    .as_ref()
                    .map(|s| format!("({s})"))
                    .unwrap_or_default();
                let pad = namew.saturating_sub(nm.chars().count() + sec.len());
                vec![
                    Span::new(nm, ctx.th.flag),
                    Span::new(sec, ctx.th.dim),
                    Span::plain(" ".repeat(pad + 2)),
                    Span::new(format!("{:<5}", d.format.label()), ctx.th.arg),
                    Span::plain("  "),
                    Span::new(index::describe(d), ctx.th.text),
                ]
            })
            .collect();
        finish(lines)?;
        return Ok(0);
    }

    if cli.args.is_empty() {
        let mut c = Cli::command();
        let _ = c.print_help();
        eprintln!();
        return Ok(2);
    }

    // stdin / direct file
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
            if cli.raw {
                return pager::print_all(&text)
                    .map(|_| 0)
                    .map_err(|e| e.to_string());
            }
            let fmt = forced.unwrap_or(Format::Text);
            return finish(render_text(fmt, &text, &ctx.th, ctx.width)).map(|_| 0);
        }
        let p = Path::new(a);
        if (a.contains('/') || a.contains('\\') || a.contains('.')) && p.is_file() {
            let (fmt, gz) = classify_loose(p);
            let text = index::read_file(p, gz)?;
            if cli.where_ {
                println!("{}", p.display());
                return Ok(0);
            }
            if cli.raw {
                return pager::print_all(&text)
                    .map(|_| 0)
                    .map_err(|e| e.to_string());
            }
            return finish(render_text(
                forced.unwrap_or(fmt),
                &text,
                &ctx.th,
                ctx.width,
            ))
            .map(|_| 0);
        }
    }

    let (section, mut names): (Option<String>, Vec<String>) =
        if cli.args.len() >= 2 && is_section_arg(&cli.args[0]) {
            (Some(cli.args[0].clone()), cli.args[1..].to_vec())
        } else {
            (None, cli.args.clone())
        };
    if names.len() > 1 {
        let joined = names.join("-");
        if !index::find(&docs, &joined, section.as_deref()).is_empty() {
            names = vec![joined];
        }
    }

    let mut out: Vec<Line> = Vec::new();
    let mut code = 0;
    let mut where_out: Vec<String> = Vec::new();
    let multi = names.len() > 1;
    for name in &names {
        let hits = index::find(&docs, name, section.as_deref());
        if cli.where_ {
            if hits.is_empty() {
                code = 1;
            }
            where_out.extend(hits.iter().map(|d| d.path.display().to_string()));
            continue;
        }
        if hits.is_empty() {
            if !cli.no_fallback && section.is_none() {
                if let Some((text, cmd)) = helpcap::capture_help(name) {
                    if multi || !out.is_empty() {
                        out.push(separator(&ctx.th, name, ctx.width));
                    }
                    out.extend(render::plain::render_help(&text, &ctx.th, ctx.width));
                    out.push(Vec::new());
                    out.push(dim_note(&ctx.th, format!("(no doc found; showing output of `{cmd}` — save it with: man --import {name})")));
                    continue;
                }
            }
            code = 1;
            let mut msg = match &section {
                Some(s) => format!("man: no manual entry for '{name}' in section {s}"),
                None => format!("man: no manual entry for '{name}'"),
            };
            let sug = index::suggest(&docs, name);
            if !sug.is_empty() {
                msg.push_str(&format!("\n     did you mean: {}?", sug.join(", ")));
            }
            msg.push_str(&format!(
                "\n     add docs: man --add FILE-OR-FOLDER --name {name}   (folder: {})",
                primary.display()
            ));
            eprintln!("{msg}");
            continue;
        }
        let shown: Vec<&&Doc> = if cli.all {
            hits.iter().collect()
        } else {
            hits.iter().take(1).collect()
        };
        for d in shown {
            let text = match index::load(d) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("man: {e}");
                    code = 1;
                    continue;
                }
            };
            if multi || cli.all || !out.is_empty() {
                out.push(separator(&ctx.th, &d.path.display().to_string(), ctx.width));
            }
            if cli.raw {
                out.extend(text.lines().map(|l| vec![Span::plain(l.to_string())]));
            } else {
                out.extend(render_text(
                    forced.unwrap_or(d.format),
                    &text,
                    &ctx.th,
                    ctx.width,
                ));
            }
        }
        if !cli.all && hits.len() > 1 && !cli.raw {
            let others: Vec<String> = hits
                .iter()
                .skip(1)
                .map(|d| d.path.display().to_string())
                .collect();
            out.push(Vec::new());
            out.push(dim_note(
                &ctx.th,
                format!(
                    "({} more: {} — `man -a {name}` shows all)",
                    others.len(),
                    others.join(", ")
                ),
            ));
        }
    }
    if cli.where_ {
        for p in &where_out {
            println!("{p}");
        }
        return Ok(code);
    }
    if !out.is_empty() {
        finish(out)?;
    }
    Ok(code)
}

fn classify_loose(p: &Path) -> (Format, bool) {
    match index::classify(p) {
        Some((_, _, f, gz)) => (f, gz),
        None => (Format::Text, false),
    }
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
    std::process::exit(code);
}
