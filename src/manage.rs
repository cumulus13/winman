//! `--init`, `--add`, `--import`.

use crate::helpcap;
use crate::index::{classify, is_generic_name};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub fn init(primary: &Path) -> Result<(), String> {
    fs::create_dir_all(primary).map_err(|e| format!("{}: {e}", primary.display()))
}

fn copy_file(src: &Path, dest: &Path) -> Result<bool, String> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let existed = dest.exists();
    fs::copy(src, dest).map_err(|e| format!("{} -> {}: {e}", src.display(), dest.display()))?;
    Ok(existed)
}

fn report(dest: &Path, existed: bool) {
    println!(
        "{} {}",
        if existed { "updated" } else { "added  " },
        dest.display()
    );
}

/// Copy files/folders into the primary docs folder. Returns the number of failures.
pub fn add(paths: &[PathBuf], name: Option<&str>, primary: &Path) -> usize {
    let mut failures = 0;
    for p in paths {
        let res = if p.is_dir() {
            add_dir(p, name, primary)
        } else if p.is_file() {
            add_file(p, name, primary)
        } else {
            Err(format!("{}: no such file or directory", p.display()))
        };
        if let Err(e) = res {
            eprintln!("man: {e}");
            failures += 1;
        }
    }
    failures
}

fn add_file(p: &Path, name: Option<&str>, primary: &Path) -> Result<(), String> {
    let (stem, _, _, _) = classify(p).ok_or_else(|| format!("{}: unsupported file type (supported: .md .html .txt .rst .1-.9 .man .roff .help, optionally .gz)", p.display()))?;
    let fname = p.file_name().ok_or("bad path")?;
    let dest = match name {
        Some(n) => primary.join(n).join(fname),
        None => {
            if is_generic_name(&stem) {
                return Err(format!("{}: generic file name '{stem}'; say which tool it documents: man --add {} --name TOOL", p.display(), p.display()));
            }
            primary.join(fname)
        }
    };
    let existed = copy_file(p, &dest)?;
    report(&dest, existed);
    Ok(())
}

fn add_dir(p: &Path, name: Option<&str>, primary: &Path) -> Result<(), String> {
    let base = match name {
        Some(n) => n.to_string(),
        None => p
            .canonicalize()
            .unwrap_or_else(|_| p.to_path_buf())
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .ok_or("cannot derive a name from this folder; use --name")?,
    };
    let walker = WalkDir::new(p)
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
    let mut n = 0;
    for e in walker.flatten() {
        if !e.file_type().is_file() || classify(e.path()).is_none() {
            continue;
        }
        let rel = e.path().strip_prefix(p).unwrap_or(e.path());
        let dest = primary.join(&base).join(rel);
        let existed = copy_file(e.path(), &dest)?;
        report(&dest, existed);
        n += 1;
    }
    if n == 0 {
        return Err(format!("{}: no documentation files found", p.display()));
    }
    Ok(())
}

/// Capture `tool --help` and store it as `<tool>.help` in the primary folder.
pub fn import(tools: &[String], primary: &Path) -> usize {
    let mut failures = 0;
    for t in tools {
        match helpcap::capture_help(t) {
            Some((text, cmd)) => {
                let dest = primary.join(format!("{}.help", crate::index::norm_name(t)));
                if let Some(d) = dest.parent() {
                    let _ = fs::create_dir_all(d);
                }
                match fs::write(&dest, text) {
                    Ok(()) => println!("imported `{cmd}` -> {}", dest.display()),
                    Err(e) => {
                        eprintln!("man: {}: {e}", dest.display());
                        failures += 1;
                    }
                }
            }
            None => {
                eprintln!("man: {t}: not found on PATH, or it printed no usable help");
                failures += 1;
            }
        }
    }
    failures
}

/// Delete docs for each NAME from the primary folder (`<primary>/NAME/` and flat `NAME.*` files).
/// Without `yes` it only lists what would be removed. Returns the number of failures
/// (names with nothing to remove count as failures).
pub fn remove(names: &[String], primary: &Path, yes: bool) -> usize {
    let mut failures = 0;
    for name in names {
        let n = crate::index::norm_name(name);
        let mut targets: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = fs::read_dir(primary) {
            for e in rd.flatten() {
                let p = e.path();
                let fname = e.file_name().to_string_lossy().to_ascii_lowercase();
                if p.is_dir() {
                    if fname == n {
                        targets.push(p);
                    }
                } else if classify(&p).is_some_and(|c| c.0.to_ascii_lowercase() == n) {
                    targets.push(p);
                }
            }
        }
        if targets.is_empty() {
            eprintln!("man: {name}: nothing to remove in {}", primary.display());
            failures += 1;
            continue;
        }
        for t in targets {
            if !yes {
                println!("would remove {}", t.display());
                continue;
            }
            let res = if t.is_dir() {
                fs::remove_dir_all(&t)
            } else {
                fs::remove_file(&t)
            };
            match res {
                Ok(()) => println!("removed {}", t.display()),
                Err(e) => {
                    eprintln!("man: {}: {e}", t.display());
                    failures += 1;
                }
            }
        }
    }
    if !yes {
        eprintln!("(dry run: add --yes to delete)");
    }
    failures
}
