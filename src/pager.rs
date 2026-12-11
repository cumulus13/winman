//! Output paging: external pager (`MAN_PAGER`/`PAGER`) or the built-in viewer.

use crate::render::{to_ansi, ColorMode, Line};
use crate::viewer;
use std::io::{self, Write};
use std::process::{Command, Stdio};

pub struct Opts {
    pub title: String,
    pub pattern: Option<String>,
    pub external: Option<String>,
    pub keep: bool,
}

pub fn show(
    render: &dyn Fn(usize) -> Vec<Line>,
    mode: ColorMode,
    cols: usize,
    rows: usize,
    opts: &Opts,
) -> io::Result<()> {
    let lines = render(cols);
    if opts.pattern.is_none() {
        if lines.len() < rows {
            return print_all(&to_ansi(&lines, mode));
        }
        match opts
            .external
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            Some("none") => return print_all(&to_ansi(&lines, mode)),
            Some("builtin") | None => {}
            Some(cmd) => {
                if run_external(cmd, &to_ansi(&lines, mode)).is_ok() {
                    return Ok(());
                }
            }
        }
    }
    let vopts = viewer::Options {
        title: opts.title.clone(),
        pattern: opts.pattern.clone(),
    };
    match viewer::run(render, mode, &vopts) {
        Ok(()) if opts.keep => print_all(&to_ansi(&render(cols), mode)),
        Ok(()) => Ok(()),
        Err(_) => print_all(&to_ansi(&lines, mode)),
    }
}

pub fn print_all(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|_| out.flush()) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        r => r,
    }
}

fn run_external(cmd: &str, text: &str) -> io::Result<()> {
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(cmd);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    };
    if std::env::var_os("LESS").is_none() {
        c.env("LESS", "-FRX");
    }
    let mut child = c.stdin(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    child.wait()?;
    Ok(())
}
