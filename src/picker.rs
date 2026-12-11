//! Interactive fuzzy picker for large doc collections: type to filter, arrows to move, Enter to open.

use crate::render::theme::Theme;
use crate::render::{text_width, to_ansi, ColorMode, Line, Span};
use crate::viewer::clip_line;
use crossterm::cursor;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal;
use std::io::{self, Write};

pub struct Entry {
    pub label: String,
    pub fmt: &'static str,
    pub desc: String,
    label_l: String,
    desc_l: String,
}

impl Entry {
    pub fn new(label: String, fmt: &'static str, desc: String) -> Entry {
        let label_l = label.to_lowercase();
        let desc_l = desc.to_lowercase();
        Entry {
            label,
            fmt,
            desc,
            label_l,
            desc_l,
        }
    }
}

/// Greedy subsequence match; returns the number of skipped characters.
fn subseq_gap(hay: &str, needle: &str) -> Option<i64> {
    let mut it = hay.chars();
    let mut gap = 0i64;
    for n in needle.chars() {
        loop {
            match it.next() {
                Some(c) if c == n => break,
                Some(_) => gap += 1,
                None => return None,
            }
        }
    }
    Some(gap)
}

/// Score of an entry for a query: every whitespace-separated word must match
/// (substring of the label > substring of the description > subsequence of the label).
pub fn score(query: &str, label_l: &str, desc_l: &str) -> Option<i64> {
    let mut total = 0i64;
    for tok in query.split_whitespace() {
        let t = tok.to_lowercase();
        let s = if let Some(p) = label_l.find(&t) {
            let bonus = if p == 0 {
                500
            } else if label_l[..p].ends_with(['/', '-', '_', '.']) {
                300
            } else {
                0
            };
            1000 + bonus - p as i64
        } else if desc_l.contains(&t) {
            200
        } else {
            100 - subseq_gap(label_l, &t)?.min(90)
        };
        total += s;
    }
    Some(total - label_l.len() as i64)
}

pub struct Picker {
    entries: Vec<Entry>,
    query: String,
    filtered: Vec<usize>,
    sel: usize,
    top: usize,
    rows: usize,
    cols: usize,
    mode: ColorMode,
    th: Theme,
}

pub enum Outcome {
    Continue,
    Cancel,
    Pick(usize),
}

impl Picker {
    pub fn new(
        entries: Vec<Entry>,
        th: Theme,
        mode: ColorMode,
        cols: usize,
        rows: usize,
        query: &str,
    ) -> Picker {
        let mut p = Picker {
            entries,
            query: query.to_string(),
            filtered: Vec::new(),
            sel: 0,
            top: 0,
            rows: rows.max(6),
            cols: cols.max(30),
            mode,
            th,
        };
        p.refilter();
        p
    }

    fn refilter(&mut self) {
        let q = self.query.clone();
        let mut v: Vec<(i64, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| score(&q, &e.label_l, &e.desc_l).map(|s| (s, i)))
            .collect();
        if q.trim().is_empty() {
            v.sort_by(|a, b| self.entries[a.1].label_l.cmp(&self.entries[b.1].label_l));
        } else {
            v.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| self.entries[a.1].label_l.cmp(&self.entries[b.1].label_l))
            });
        }
        self.filtered = v.into_iter().map(|(_, i)| i).collect();
        self.sel = 0;
        self.top = 0;
    }

    fn list_height(&self) -> usize {
        self.rows - 3
    }

    fn move_sel(&mut self, d: isize) {
        if self.filtered.is_empty() {
            return;
        }
        let max = self.filtered.len() as isize - 1;
        self.sel = (self.sel as isize + d).clamp(0, max) as usize;
        let h = self.list_height();
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + h {
            self.top = self.sel + 1 - h;
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Outcome {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let h = self.list_height() as isize;
        match k.code {
            KeyCode::Esc => return Outcome::Cancel,
            KeyCode::Char('c') | KeyCode::Char('g') if ctrl => return Outcome::Cancel,
            KeyCode::Enter => {
                if let Some(&i) = self.filtered.get(self.sel) {
                    return Outcome::Pick(i);
                }
            }
            KeyCode::Up => self.move_sel(-1),
            KeyCode::Down => self.move_sel(1),
            KeyCode::Char('p') if ctrl => self.move_sel(-1),
            KeyCode::Char('n') if ctrl => self.move_sel(1),
            KeyCode::PageUp => self.move_sel(-h),
            KeyCode::PageDown => self.move_sel(h),
            KeyCode::Home => self.move_sel(isize::MIN / 2),
            KeyCode::End => self.move_sel(isize::MAX / 2),
            KeyCode::Backspace => {
                self.query.pop();
                self.refilter();
            }
            KeyCode::Char('u') if ctrl => {
                self.query.clear();
                self.refilter();
            }
            KeyCode::Char('w') if ctrl => {
                let t = self.query.trim_end().len();
                let cut = self.query[..t].rfind(' ').map_or(0, |i| i + 1);
                self.query.truncate(cut);
                self.refilter();
            }
            KeyCode::Char(c) if !ctrl => {
                self.query.push(c);
                self.refilter();
            }
            _ => {}
        }
        Outcome::Continue
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.cols = cols.max(30);
        self.rows = rows.max(6);
        self.move_sel(0);
    }

    #[cfg(test)]
    pub fn selected(&self) -> Option<usize> {
        self.filtered.get(self.sel).copied()
    }

    #[cfg(test)]
    pub fn match_count(&self) -> usize {
        self.filtered.len()
    }

    pub fn screen(&self) -> String {
        let th = &self.th;
        let h = self.list_height();
        let mut buf = String::from("\x1b[H");
        buf.push_str(&format!("\x1b[1m> {}\x1b[0m\x1b[K\r\n", self.query));
        buf.push_str(&format!(
            "\x1b[2m  {}/{} docs\x1b[0m\x1b[K\r\n",
            self.filtered.len(),
            self.entries.len()
        ));
        let namew = self
            .filtered
            .iter()
            .skip(self.top)
            .take(h)
            .map(|&i| text_width(&self.entries[i].label))
            .max()
            .unwrap_or(10)
            .clamp(10, 40);
        for row in 0..h {
            let idx = self.top + row;
            if let Some(&ei) = self.filtered.get(idx) {
                let e = &self.entries[ei];
                let lw = text_width(&e.label);
                let pad = namew.saturating_sub(lw);
                let mut line: Line = vec![
                    Span::plain(if idx == self.sel { "▶ " } else { "  " }),
                    Span::new(e.label.clone(), th.flag),
                    Span::plain(" ".repeat(pad + 2)),
                    Span::new(format!("{:<5}", e.fmt), th.arg),
                    Span::plain("  "),
                    Span::new(e.desc.clone(), th.text),
                ];
                line = clip_line(&line, self.cols);
                if idx == self.sel {
                    let w = text_width(&line.iter().map(|s| s.text.as_str()).collect::<String>());
                    line.push(Span::plain(" ".repeat(self.cols.saturating_sub(w))));
                    for s in line.iter_mut() {
                        s.style.reverse = true;
                    }
                }
                buf.push_str(to_ansi(&[line], self.mode).trim_end_matches('\n'));
            }
            buf.push_str("\x1b[0m\x1b[K\r\n");
        }
        buf.push_str("\x1b[2m↑↓ select · PgUp/PgDn · Enter open · Esc cancel · words are ANDed, e.g. `mpd usage`\x1b[0m\x1b[K");
        buf
    }
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = execute!(out, cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

/// Run the picker; returns the index into the entries passed in, or None if cancelled.
pub fn run(
    entries: Vec<Entry>,
    th: Theme,
    mode: ColorMode,
    query: &str,
) -> io::Result<Option<usize>> {
    let (cols, rows) = terminal::size()
        .map(|(c, r)| (c as usize, r as usize))
        .unwrap_or((80, 24));
    let mut p = Picker::new(entries, th, mode, cols, rows, query);
    terminal::enable_raw_mode()?;
    let mut out = io::stdout();
    let _g = Guard;
    execute!(out, terminal::EnterAlternateScreen, cursor::Show)?;
    loop {
        out.write_all(p.screen().as_bytes())?;
        out.flush()?;
        match event::read()? {
            Event::Key(k) if k.kind != KeyEventKind::Release => match p.key(k) {
                Outcome::Continue => {}
                Outcome::Cancel => return Ok(None),
                Outcome::Pick(i) => return Ok(Some(i)),
            },
            Event::Resize(c, r) => p.resize(c as usize, r as usize),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::theme;

    fn entries() -> Vec<Entry> {
        vec![
            Entry::new(
                "mpd-lyrics".into(),
                "md",
                "Synchronised lyrics for MPD".into(),
            ),
            Entry::new("mpd-lyrics/USAGE".into(), "md", "Shows fade lines".into()),
            Entry::new(
                "mpd-lyrics/ARCHITECTURE".into(),
                "md",
                "small packages".into(),
            ),
            Entry::new("gntp-hub".into(), "md", "GNTP proxy".into()),
            Entry::new("gntp-hub/api".into(), "md", "POST /notify".into()),
            Entry::new("tmux".into(), "man", "terminal multiplexer".into()),
        ]
    }

    fn picker(q: &str) -> Picker {
        Picker::new(
            entries(),
            theme::by_name("fruity").unwrap(),
            ColorMode::None,
            80,
            10,
            q,
        )
    }

    fn labels(p: &Picker) -> Vec<String> {
        p.filtered
            .iter()
            .map(|&i| p.entries[i].label.clone())
            .collect()
    }

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn empty_query_lists_all_sorted() {
        let p = picker("");
        assert_eq!(p.match_count(), 6);
        assert_eq!(labels(&p)[0], "gntp-hub");
    }

    #[test]
    fn words_are_anded_and_ranked() {
        let p = picker("mpd usage");
        assert_eq!(labels(&p), vec!["mpd-lyrics/USAGE"]);
        let p = picker("lyr");
        assert_eq!(labels(&p)[0], "mpd-lyrics");
        let p = picker("terminal");
        assert_eq!(labels(&p), vec!["tmux"]);
        let p = picker("zzz");
        assert_eq!(p.match_count(), 0);
    }

    #[test]
    fn subsequence_fallback() {
        let p = picker("gtp");
        assert!(labels(&p).contains(&"gntp-hub".to_string()));
    }

    #[test]
    fn typing_moving_and_picking() {
        let mut p = picker("");
        for c in "mpd".chars() {
            p.key(key(KeyCode::Char(c)));
        }
        assert_eq!(p.match_count(), 3);
        p.key(key(KeyCode::Down));
        assert!(
            matches!(p.key(key(KeyCode::Enter)), Outcome::Pick(i) if p.entries[i].label == "mpd-lyrics/USAGE" || p.entries[i].label == "mpd-lyrics/ARCHITECTURE")
        );
        p.key(key(KeyCode::Backspace));
        assert_eq!(p.query, "mp");
        assert!(matches!(p.key(key(KeyCode::Esc)), Outcome::Cancel));
        let scr = p.screen();
        assert!(scr.contains("> mp") && scr.contains("docs"), "{scr:?}");
    }

    #[test]
    fn selection_scrolls() {
        let many: Vec<Entry> = (0..50)
            .map(|i| Entry::new(format!("doc{i:02}"), "md", String::new()))
            .collect();
        let mut p = Picker::new(
            many,
            theme::by_name("fruity").unwrap(),
            ColorMode::None,
            80,
            10,
            "",
        );
        for _ in 0..20 {
            p.key(key(KeyCode::Down));
        }
        assert_eq!(
            p.selected().map(|i| p.entries[i].label.clone()),
            Some("doc20".into())
        );
        assert!(p.top > 0 && p.sel < p.top + p.list_height());
        p.key(key(KeyCode::End));
        assert_eq!(p.sel, 49);
        p.key(key(KeyCode::Home));
        assert_eq!((p.sel, p.top), (0, 0));
    }
}
