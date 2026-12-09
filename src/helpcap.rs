//! Fallback for tools without docs: run `<tool> --help` (and friends) and capture the output.

use crate::index::decode_text;
use crate::render::strip_ansi;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn find_in_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') || name.contains('\\') {
        let p = PathBuf::from(name);
        return p.is_file().then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        let pe = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let mut v: Vec<String> = pe
            .split(';')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
            .collect();
        v.insert(0, String::new());
        v
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for e in &exts {
            let cand = dir.join(format!("{name}{e}"));
            if is_executable(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

fn looks_like_help(t: &str) -> bool {
    let l = t.to_ascii_lowercase();
    l.contains("usage")
        || l.contains("options")
        || l.contains("--help")
        || l.contains("commands")
        || l.contains("syntax")
}

fn run(exe: &Path, args: &[&str], timeout: Duration) -> Option<(String, bool)> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut so = child.stdout.take()?;
    let mut se = child.stderr.take()?;
    let t1 = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = so.read_to_end(&mut v);
        v
    });
    let t2 = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = se.read_to_end(&mut v);
        v
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => break None,
        }
    };
    let out = t1.join().unwrap_or_default();
    let err = t2.join().unwrap_or_default();
    let status = status?;
    let bytes = if out.iter().any(|b| !b.is_ascii_whitespace()) {
        out
    } else {
        err
    };
    let text = decode_text(&bytes).ok()?;
    Some((strip_ansi(&text), status.success()))
}

/// Returns (help text, command line shown to the user).
pub fn capture_help(name: &str) -> Option<(String, String)> {
    let exe = find_in_path(name)?;
    let attempts: &[&[&str]] = if cfg!(windows) {
        &[&["--help"], &["-h"], &["/?"]]
    } else {
        &[&["--help"], &["-h"]]
    };
    for args in attempts {
        if let Some((text, ok)) = run(&exe, args, Duration::from_secs(5)) {
            let t = text.trim();
            if t.len() >= 12 && (ok || looks_like_help(t)) {
                return Some((format!("{t}\n"), format!("{name} {}", args.join(" "))));
            }
        }
    }
    None
}
