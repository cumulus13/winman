//! Output paging: external pager (`MAN_PAGER`/`PAGER`) or a small built-in one.

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;
use std::io::{self, Write};
use std::process::{Command, Stdio};

struct RawGuard;
impl Drop for RawGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

pub fn show(text: &str, rows: usize, pager: Option<&str>) -> io::Result<()> {
    let n = text.lines().count();
    if n < rows {
        return print_all(text);
    }
    if let Some(cmd) = pager.map(str::trim).filter(|c| !c.is_empty()) {
        if run_external(cmd, text).is_ok() {
            return Ok(());
        }
    }
    builtin(text, rows)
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

fn builtin(text: &str, rows: usize) -> io::Result<()> {
    let lines: Vec<&str> = text.lines().collect();
    let page = rows.saturating_sub(1).max(1);
    let mut out = io::stdout().lock();
    terminal::enable_raw_mode()?;
    let _guard = RawGuard;
    let mut pos = 0usize;
    let mut chunk = page;
    loop {
        let end = (pos + chunk).min(lines.len());
        for l in &lines[pos..end] {
            write!(out, "{l}\x1b[0m\r\n")?;
        }
        pos = end;
        if pos >= lines.len() {
            break;
        }
        let pct = pos * 100 / lines.len();
        write!(
            out,
            "\x1b[7m -- More -- ({pct}%)  space: page  enter: line  q: quit \x1b[0m"
        )?;
        out.flush()?;
        chunk = loop {
            if let Event::Key(k) = event::read()? {
                if k.kind == KeyEventKind::Release {
                    continue;
                }
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                match k.code {
                    KeyCode::Char(' ') | KeyCode::PageDown | KeyCode::Char('f') => break page,
                    KeyCode::Enter | KeyCode::Down | KeyCode::Char('j') => break 1,
                    KeyCode::End | KeyCode::Char('G') => break usize::MAX / 2,
                    KeyCode::Char('q') | KeyCode::Esc => {
                        write!(out, "\r\x1b[2K")?;
                        out.flush()?;
                        return Ok(());
                    }
                    KeyCode::Char('c') if ctrl => {
                        write!(out, "\r\x1b[2K")?;
                        out.flush()?;
                        return Ok(());
                    }
                    _ => {}
                }
            }
        };
        write!(out, "\r\x1b[2K")?;
    }
    out.flush()
}
