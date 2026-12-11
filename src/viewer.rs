//! Built-in full-screen pager with less/vim-style navigation and regex search.
//!
//! Keys: j/k/↑/↓/Enter line · space/f/PgDn page · b/PgUp page back · d/u half page · g/G top/bottom ·
//! `/` `?` search forward/backward · n/N next/previous match · Esc clear highlight · h help · q quit.

use crate::render::{text_width, to_ansi, ColorMode, Line, Rgb, Span, Style};
use crossterm::cursor;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal;
use regex::{Regex, RegexBuilder};
use std::io::{self, Write};

pub struct Options {
    pub title: String,
    pub pattern: Option<String>,
}

/// Smart-case regex (case-insensitive unless the pattern has an uppercase letter);
/// an invalid regex is searched as a literal string.
pub fn build_regex(p: &str) -> Regex {
    let ci = !p.chars().any(|c| c.is_uppercase());
    RegexBuilder::new(p)
        .case_insensitive(ci)
        .build()
        .unwrap_or_else(|_| {
            RegexBuilder::new(&regex::escape(p))
                .case_insensitive(ci)
                .build()
                .expect("escaped pattern is valid")
        })
}

pub fn plain_of(l: &Line) -> String {
    l.iter().map(|s| s.text.as_str()).collect()
}

pub fn find_hits(plain: &[String], re: &Regex) -> Vec<usize> {
    plain
        .iter()
        .enumerate()
        .filter(|(_, p)| re.find_iter(p).any(|m| !m.is_empty()))
        .map(|(i, _)| i)
        .collect()
}

/// Next hit strictly after/before `from`; wraps around. Returns (line, wrapped).
pub fn next_hit(hits: &[usize], from: usize, forward: bool) -> Option<(usize, bool)> {
    if hits.is_empty() {
        return None;
    }
    if forward {
        match hits.iter().find(|&&h| h > from) {
            Some(&h) => Some((h, false)),
            None => Some((hits[0], true)),
        }
    } else {
        match hits.iter().rev().find(|&&h| h < from) {
            Some(&h) => Some((h, false)),
            None => Some((*hits.last().unwrap(), true)),
        }
    }
}

fn hl_style(base: Style, current: bool, mode: ColorMode) -> Style {
    if mode == ColorMode::None {
        Style {
            reverse: true,
            ..base
        }
    } else {
        Style {
            fg: Some(Rgb(0, 0, 0)),
            bg: Some(if current {
                Rgb(255, 140, 0)
            } else {
                Rgb(255, 215, 0)
            }),
            bold: true,
            italic: false,
            underline: false,
            reverse: false,
        }
    }
}

/// Split spans at match boundaries and restyle the matched parts.
pub fn highlight_line(line: &Line, re: &Regex, current: bool, mode: ColorMode) -> Line {
    let plain = plain_of(line);
    let ms: Vec<(usize, usize)> = re
        .find_iter(&plain)
        .filter(|m| !m.is_empty())
        .map(|m| (m.start(), m.end()))
        .collect();
    if ms.is_empty() {
        return line.clone();
    }
    let mut out: Line = Vec::new();
    let mut off = 0usize;
    for sp in line {
        let (s0, s1) = (off, off + sp.text.len());
        let mut pos = s0;
        for &(a, b) in &ms {
            if b <= pos || a >= s1 {
                continue;
            }
            let a = a.max(pos);
            let b = b.min(s1);
            if a > pos {
                out.push(Span::new(&sp.text[pos - s0..a - s0], sp.style));
            }
            out.push(Span::new(
                &sp.text[a - s0..b - s0],
                hl_style(sp.style, current, mode),
            ));
            pos = b;
        }
        if pos < s1 {
            out.push(Span::new(&sp.text[pos - s0..], sp.style));
        }
        off = s1;
    }
    out
}

pub fn clip_line(l: &Line, cols: usize) -> Line {
    let mut out: Line = Vec::new();
    let mut w = 0usize;
    for sp in l {
        let sw = text_width(&sp.text);
        if w + sw <= cols {
            out.push(sp.clone());
            w += sw;
            continue;
        }
        let mut t = String::new();
        for ch in sp.text.chars() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if w + cw > cols {
                break;
            }
            t.push(ch);
            w += cw;
        }
        if !t.is_empty() {
            out.push(Span::new(t, sp.style));
        }
        break;
    }
    out
}

const HELP: &[&str] = &[
    " man pager — keys",
    "",
    "  j  ↓  Enter        line down            k  ↑            line up",
    "  space  f  PgDn     page down            b  PgUp         page up",
    "  d / u              half page down / up  g  Home / G  End   top / bottom",
    "",
    "  /pattern           search forward       ?pattern        search backward",
    "  n / N              next / previous match",
    "  Esc                clear highlight      (patterns are regex; smart-case)",
    "",
    "  r  Ctrl-L          redraw               h  F1           this help",
    "  q  Ctrl-C          quit",
    "",
    "  press any key to return",
];

pub struct View<'a> {
    render: &'a dyn Fn(usize) -> Vec<Line>,
    lines: Vec<Line>,
    plain: Vec<String>,
    pub top: usize,
    rows: usize,
    cols: usize,
    mode: ColorMode,
    title: String,
    pat: Option<(String, Regex)>,
    hits: Vec<usize>,
    cur: Option<usize>,
    msg: String,
    prompt: Option<(char, String)>,
    help: bool,
}

impl<'a> View<'a> {
    pub fn new(
        render: &'a dyn Fn(usize) -> Vec<Line>,
        mode: ColorMode,
        cols: usize,
        rows: usize,
        title: String,
    ) -> Self {
        let lines = render(cols);
        let plain = lines.iter().map(plain_of).collect();
        View {
            render,
            lines,
            plain,
            top: 0,
            rows: rows.max(3),
            cols: cols.max(20),
            mode,
            title,
            pat: None,
            hits: Vec::new(),
            cur: None,
            msg: String::new(),
            prompt: None,
            help: false,
        }
    }

    fn height(&self) -> usize {
        self.rows - 1
    }

    fn max_top(&self) -> usize {
        self.lines.len().saturating_sub(self.height())
    }

    fn scroll_to(&mut self, t: usize) {
        self.top = t.min(self.max_top());
    }

    fn scroll_by(&mut self, d: isize) {
        let t = (self.top as isize + d).max(0) as usize;
        self.scroll_to(t);
    }

    fn jump_to_line(&mut self, line: usize) {
        self.cur = Some(line);
        self.scroll_to(line.saturating_sub(2));
    }

    /// `base`: None = include line 0 (initial search); Some(l) = strictly after/before `l`.
    pub fn search(&mut self, pattern: &str, forward: bool, base: Option<usize>) {
        let re = build_regex(pattern);
        self.hits = find_hits(&self.plain, &re);
        self.pat = Some((pattern.to_string(), re));
        self.msg.clear();
        if self.hits.is_empty() {
            self.cur = None;
            self.msg = format!("Pattern not found: {pattern}");
            return;
        }
        let found = match base {
            None => Some((self.hits[0], false)),
            Some(b) => next_hit(&self.hits, b, forward),
        };
        if let Some((line, wrapped)) = found {
            if wrapped {
                self.msg = if forward {
                    "search hit BOTTOM, continuing at TOP".into()
                } else {
                    "search hit TOP, continuing at BOTTOM".into()
                };
            }
            self.jump_to_line(line);
        }
    }

    fn repeat(&mut self, same_direction: bool, last_forward: bool) {
        let Some((p, _)) = self.pat.clone() else {
            self.msg = "No previous search pattern".into();
            return;
        };
        let forward = last_forward == same_direction;
        let base = self.cur.unwrap_or(self.top);
        self.search(&p, forward, Some(base));
    }

    /// Handle a key. Returns true when the viewer should exit.
    pub fn key(&mut self, k: KeyEvent, last_forward: &mut bool) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if self.help {
            self.help = false;
            return false;
        }
        if let Some((kind, mut text)) = self.prompt.take() {
            match k.code {
                KeyCode::Esc => {}
                KeyCode::Char('c') if ctrl => {}
                KeyCode::Enter => {
                    let fwd = kind == '/';
                    *last_forward = fwd;
                    if text.is_empty() {
                        self.repeat(true, fwd);
                    } else {
                        let base = self.top;
                        self.search(&text, fwd, Some(base));
                    }
                }
                KeyCode::Backspace => {
                    if text.pop().is_some() {
                        self.prompt = Some((kind, text));
                    }
                }
                KeyCode::Char('u') if ctrl => self.prompt = Some((kind, String::new())),
                KeyCode::Char(c) if !ctrl => {
                    text.push(c);
                    self.prompt = Some((kind, text));
                }
                _ => self.prompt = Some((kind, text)),
            }
            return false;
        }
        self.msg.clear();
        let h = self.height() as isize;
        match k.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => return true,
            KeyCode::Char('c') if ctrl => return true,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Enter | KeyCode::Char('e') => {
                self.scroll_by(1)
            }
            KeyCode::Char('k') | KeyCode::Up | KeyCode::Char('y') => self.scroll_by(-1),
            KeyCode::Char(' ') | KeyCode::PageDown | KeyCode::Char('f') => self.scroll_by(h - 1),
            KeyCode::Char('b') | KeyCode::PageUp => self.scroll_by(-(h - 1)),
            KeyCode::Char('d') => self.scroll_by(h / 2),
            KeyCode::Char('u') => self.scroll_by(-(h / 2)),
            KeyCode::Char('g') | KeyCode::Home => self.scroll_to(0),
            KeyCode::Char('G') | KeyCode::End => self.scroll_to(self.max_top()),
            KeyCode::Char('/') => self.prompt = Some(('/', String::new())),
            KeyCode::Char('?') => self.prompt = Some(('?', String::new())),
            KeyCode::Char('n') => self.repeat(true, *last_forward),
            KeyCode::Char('N') => self.repeat(false, *last_forward),
            KeyCode::Esc => {
                self.pat = None;
                self.hits.clear();
                self.cur = None;
            }
            KeyCode::Char('h') | KeyCode::Char('H') | KeyCode::F(1) => self.help = true,
            _ => {}
        }
        false
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.cols = cols.max(20);
        self.rows = rows.max(3);
        self.lines = (self.render)(self.cols);
        self.plain = self.lines.iter().map(plain_of).collect();
        if let Some((p, re)) = self.pat.take() {
            self.hits = find_hits(&self.plain, &re);
            self.pat = Some((p, re));
        }
        self.scroll_to(self.top);
    }

    fn status(&self) -> String {
        if let Some((k, t)) = &self.prompt {
            return format!("{k}{t}");
        }
        let h = self.height();
        let last = (self.top + h).min(self.lines.len());
        let total = self.lines.len();
        let pct = (last * 100).checked_div(total).unwrap_or(100);
        let at_end = last >= total;
        let mut s = format!(
            " {}  {}-{}/{}  {}",
            self.title,
            (self.top + 1).min(total),
            last,
            total,
            if at_end {
                "END".to_string()
            } else {
                format!("{pct}%")
            }
        );
        if let Some((p, _)) = &self.pat {
            let idx = self
                .cur
                .and_then(|c| self.hits.iter().position(|&x| x == c))
                .map(|i| i + 1);
            s.push_str(&format!(
                "  /{p} [{}/{}]",
                idx.map_or("-".to_string(), |i| i.to_string()),
                self.hits.len()
            ));
        }
        if !self.msg.is_empty() {
            s = format!(" {}", self.msg);
        } else {
            s.push_str("   h:help q:quit");
        }
        s
    }

    /// Full screen as one string (starts with cursor-home, no trailing newline).
    pub fn screen(&self) -> String {
        let h = self.height();
        let mut buf = String::from("\x1b[H");
        if self.help {
            for i in 0..h {
                buf.push_str(HELP.get(i).copied().unwrap_or(""));
                buf.push_str("\x1b[0m\x1b[K\r\n");
            }
        } else {
            for i in 0..h {
                let idx = self.top + i;
                if idx < self.lines.len() {
                    let mut l = clip_line(&self.lines[idx], self.cols);
                    if let Some((_, re)) = &self.pat {
                        if self.hits.binary_search(&idx).is_ok() {
                            l = highlight_line(&l, re, self.cur == Some(idx), self.mode);
                        }
                    }
                    buf.push_str(to_ansi(&[l], self.mode).trim_end_matches('\n'));
                } else {
                    buf.push('~');
                }
                buf.push_str("\x1b[0m\x1b[K\r\n");
            }
        }
        let st = self.status();
        let st: String = clip_text(&st, self.cols);
        if self.prompt.is_some() {
            buf.push_str(&format!("\x1b[0m{st}\x1b[K"));
        } else {
            buf.push_str(&format!(
                "\x1b[7m{st}{}\x1b[0m",
                " ".repeat(self.cols.saturating_sub(text_width(&st)))
            ));
        }
        buf
    }
}

fn clip_text(s: &str, cols: usize) -> String {
    let mut w = 0;
    let mut out = String::new();
    for ch in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if w + cw > cols {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out
}

struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = execute!(out, cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

pub fn run(render: &dyn Fn(usize) -> Vec<Line>, mode: ColorMode, opts: &Options) -> io::Result<()> {
    let (cols, rows) = terminal::size()
        .map(|(c, r)| (c as usize, r as usize))
        .unwrap_or((80, 24));
    let mut view = View::new(render, mode, cols, rows, opts.title.clone());
    let mut last_forward = true;
    if let Some(p) = &opts.pattern {
        view.search(p, true, None);
    }
    terminal::enable_raw_mode()?;
    let mut out = io::stdout();
    let _guard = Guard;
    execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
    loop {
        let typing = view.prompt.is_some();
        if typing {
            execute!(out, cursor::Show)?;
        } else {
            execute!(out, cursor::Hide)?;
        }
        out.write_all(view.screen().as_bytes())?;
        out.flush()?;
        match event::read()? {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                if view.key(k, &mut last_forward) {
                    break;
                }
                if k.code == KeyCode::Char('l') && k.modifiers.contains(KeyModifiers::CONTROL)
                    || k.code == KeyCode::Char('r')
                {
                    execute!(out, terminal::Clear(terminal::ClearType::All))?;
                }
            }
            Event::Resize(c, r) => view.resize(c as usize, r as usize),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize) -> Vec<Line> {
        (0..n)
            .map(|i| {
                vec![Span::plain(format!(
                    "line {i} {}",
                    if i % 10 == 7 { "NEEDLE here" } else { "filler" }
                ))]
            })
            .collect()
    }

    fn view(n: usize, rows: usize) -> (Vec<Line>, usize) {
        (lines(n), rows)
    }

    fn k(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn smart_case_and_invalid_regex() {
        assert!(build_regex("foo").is_match("FOO"));
        assert!(!build_regex("Foo").is_match("foo"));
        assert!(build_regex("a(b").is_match("xa(by"));
    }

    #[test]
    fn hit_navigation_wraps() {
        let hits = vec![3, 10, 20];
        assert_eq!(next_hit(&hits, 3, true), Some((10, false)));
        assert_eq!(next_hit(&hits, 20, true), Some((3, true)));
        assert_eq!(next_hit(&hits, 10, false), Some((3, false)));
        assert_eq!(next_hit(&hits, 3, false), Some((20, true)));
        assert_eq!(next_hit(&[], 0, true), None);
    }

    #[test]
    fn highlight_splits_spans_and_keeps_text() {
        let line = vec![
            Span::plain("foo ba"),
            Span::new("r baz", Style::default().bold()),
        ];
        let re = build_regex("bar");
        let h = highlight_line(&line, &re, false, ColorMode::TrueColor);
        assert_eq!(plain_of(&h), "foo bar baz");
        let hl: Vec<&Span> = h.iter().filter(|s| s.style.bg.is_some()).collect();
        assert_eq!(
            hl.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            vec!["ba", "r"]
        );
    }

    #[test]
    fn clip_is_width_aware() {
        let l = vec![Span::plain("abc"), Span::plain("日本語")];
        assert_eq!(plain_of(&clip_line(&l, 6)), "abc日");
    }

    #[test]
    fn scrolling_and_search_flow() {
        let (ls, rows) = view(100, 10);
        let render = move |_c: usize| ls.clone();
        let mut v = View::new(&render, ColorMode::None, 60, rows, "t".into());
        let mut lf = true;
        assert!(!v.key(k('G'), &mut lf));
        assert_eq!(v.top, 100 - 9);
        v.key(k('g'), &mut lf);
        assert_eq!(v.top, 0);
        v.key(k(' '), &mut lf);
        assert_eq!(v.top, 8);
        v.key(k('k'), &mut lf);
        assert_eq!(v.top, 7);

        // /NEEDLE<Enter> from top 7 -> first hit after line 7 is 17
        v.key(k('/'), &mut lf);
        for c in "NEEDLE".chars() {
            v.key(k(c), &mut lf);
        }
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut lf);
        assert_eq!(v.cur, Some(17));
        assert_eq!(v.top, 15);
        let scr = v.screen();
        assert!(scr.contains("\x1b[7mNEEDLE\x1b[0m"), "{scr:?}");
        assert!(scr.contains("[2/10]"), "{scr:?}");
        v.key(k('n'), &mut lf);
        assert_eq!(v.cur, Some(27));
        v.key(k('N'), &mut lf);
        assert_eq!(v.cur, Some(17));
        // ? backward and wrap
        v.key(k('G'), &mut lf);
        v.key(k('g'), &mut lf);
        v.key(k('/'), &mut lf);
        for c in "nomatch".chars() {
            v.key(k(c), &mut lf);
        }
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &mut lf);
        assert!(v.screen().contains("Pattern not found: nomatch"));
        assert!(v.key(k('q'), &mut lf));
    }

    #[test]
    fn initial_search_includes_first_line_and_wraps_message() {
        let ls = lines(30);
        let render = move |_c: usize| ls.clone();
        let mut v = View::new(&render, ColorMode::None, 60, 10, "t".into());
        v.search("line 0 ", true, None);
        assert_eq!(v.cur, Some(0));
        v.search("NEEDLE", true, Some(27));
        assert_eq!(v.cur, Some(7));
        assert!(v.screen().contains("continuing at TOP"));
    }

    #[test]
    fn help_and_resize() {
        let ls = lines(50);
        let render = move |c: usize| ls.iter().map(|l| clip_line(l, c)).collect::<Vec<_>>();
        let mut v = View::new(&render, ColorMode::None, 60, 10, "t".into());
        let mut lf = true;
        v.key(k('h'), &mut lf);
        assert!(v.screen().contains("man pager"));
        v.key(k('x'), &mut lf);
        assert!(!v.screen().contains("man pager"));
        v.key(k('G'), &mut lf);
        v.resize(30, 30);
        assert_eq!(v.top, 50 - 29);
    }
}
