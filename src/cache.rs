//! Persistent cache of one-line descriptions, keyed by path + mtime + size, so listing and
//! searching thousands of docs does not re-read every file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

const HEADER: &str = "winman-desc-v2";

#[derive(Default)]
struct Store {
    map: HashMap<String, (u64, u64, String)>,
    loaded: bool,
    dirty: bool,
}

fn store() -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Store::default()))
}

pub fn file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("WINMAN_CACHE").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(p).join("desc.tsv"));
    }
    dirs::cache_dir().map(|d| d.join("winman").join("desc.tsv"))
}

pub fn stamp(p: &Path) -> (u64, u64) {
    match std::fs::metadata(p) {
        Ok(m) => {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() * 1000 + u64::from(d.subsec_millis()));
            (t, m.len())
        }
        Err(_) => (0, 0),
    }
}

fn load(s: &mut Store) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    let Some(f) = file() else { return };
    let Ok(text) = std::fs::read_to_string(f) else {
        return;
    };
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return;
    }
    for l in lines {
        let mut it = l.splitn(4, '\t');
        if let (Some(p), Some(t), Some(z), Some(d)) = (it.next(), it.next(), it.next(), it.next()) {
            if let (Ok(t), Ok(z)) = (t.parse(), z.parse()) {
                s.map.insert(p.to_string(), (t, z, d.to_string()));
            }
        }
    }
}

pub fn lookup(path: &Path) -> Option<String> {
    let (t, z) = stamp(path);
    let mut s = store().lock().ok()?;
    load(&mut s);
    match s.map.get(path.to_string_lossy().as_ref()) {
        Some((ct, cz, d)) if *ct == t && *cz == z => Some(d.clone()),
        _ => None,
    }
}

pub fn put(path: &Path, desc: &str) {
    let (t, z) = stamp(path);
    let key = path.to_string_lossy().to_string();
    if key.contains(['\t', '\n']) {
        return;
    }
    if let Ok(mut s) = store().lock() {
        load(&mut s);
        s.map
            .insert(key, (t, z, desc.replace(['\t', '\n', '\r'], " ")));
        s.dirty = true;
    }
}

/// Write the cache if anything changed (best effort, atomic rename).
pub fn save() {
    let Ok(mut s) = store().lock() else { return };
    if !s.dirty {
        return;
    }
    let Some(f) = file() else { return };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // forget entries of files that are gone
    s.map.retain(|p, _| Path::new(p).exists());
    let mut out = String::from(HEADER);
    out.push('\n');
    for (p, (t, z, d)) in &s.map {
        out.push_str(&format!("{p}\t{t}\t{z}\t{d}\n"));
    }
    let tmp = f.with_extension("tmp");
    if std::fs::write(&tmp, out).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
    s.dirty = false;
}
