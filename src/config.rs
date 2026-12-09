//! Where documentation lives.
//!
//! * primary folder (target of `--add`): `$WINMAN_HOME`, else `<local data dir>/winman/docs`
//!   (`%LOCALAPPDATA%\winman\docs` on Windows, `~/.local/share/winman/docs` on Linux,
//!   `~/Library/Application Support/winman/docs` on macOS)
//! * extra search folders: `$WINMAN_PATH` (list, `;` on Windows, `:` elsewhere)

use std::ffi::OsString;
use std::path::PathBuf;

fn non_empty(v: Option<OsString>) -> Option<OsString> {
    v.filter(|s| !s.is_empty())
}

pub fn primary_dir() -> PathBuf {
    if let Some(p) = non_empty(std::env::var_os("WINMAN_HOME")) {
        return PathBuf::from(p);
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("winman")
        .join("docs")
}

/// Search roots in priority order: primary folder first, then `WINMAN_PATH` entries.
pub fn roots() -> Vec<PathBuf> {
    let mut v = vec![primary_dir()];
    if let Some(p) = non_empty(std::env::var_os("WINMAN_PATH")) {
        for e in std::env::split_paths(&p) {
            if !e.as_os_str().is_empty() && !v.contains(&e) {
                v.push(e);
            }
        }
    }
    v
}
