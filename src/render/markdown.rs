//! Markdown → terminal renderer (CommonMark + tables, strikethrough, task lists).

use super::blocks::{Emit, SegKind};
use super::highlight::highlight;
use super::html;
use super::theme::Theme;
use super::wrap::wrap;
use super::{spaces, spans_width, Line, Span, Style};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

struct Tbl {
    aligns: Vec<Alignment>,
    rows: Vec<Vec<Vec<Span>>>,
    cur: Vec<Vec<Span>>,
    header_rows: usize,
}

struct Md<'a> {
    e: Emit<'a>,
    th: &'a Theme,
    inline: Vec<Span>,
    bold: u32,
    italic: u32,
    strike: u32,
    heading: Option<u8>,
    links: Vec<(String, usize)>,
    code: Option<(Option<String>, String)>,
    lists: Vec<(Option<u64>, bool)>,
    image_alt: Option<String>,
    table: Option<Tbl>,
    html_gap: bool,
}

pub(crate) fn strip_front_matter(src: &str) -> &str {
    let s = src.strip_prefix('\u{feff}').unwrap_or(src);
    if let Some(rest) = s.strip_prefix("---\n") {
        if let Some(i) = rest.find("\n---\n") {
            return &rest[i + 5..];
        }
    }
    s
}

fn list_is_loose(ev: &[Event], start: usize) -> bool {
    let mut depth = 0i32;
    for e in &ev[start..] {
        match e {
            Event::Start(Tag::List(_)) => depth += 1,
            Event::End(TagEnd::List(_)) => {
                depth -= 1;
                if depth == 0 {
                    return false;
                }
            }
            Event::Start(Tag::Paragraph) if depth == 1 => return true,
            _ => {}
        }
    }
    false
}

impl<'a> Md<'a> {
    fn cur_style(&self) -> Style {
        let th = self.th;
        let mut s = match self.heading {
            Some(1) => th.h1,
            Some(2) => th.h2,
            Some(3) => th.h3,
            Some(_) => th.h4,
            None => th.text,
        };
        if self.bold > 0 {
            s = s.merge(th.bold);
        }
        if self.italic > 0 {
            s = s.merge(th.italic);
        }
        if self.strike > 0 {
            s = s.merge(th.dim);
        }
        if !self.links.is_empty() {
            s = s.merge(th.link);
        }
        s
    }

    fn take_inline(&mut self) -> Vec<Span> {
        let mut spans = std::mem::take(&mut self.inline);
        while spans.first().is_some_and(|s| s.text.trim().is_empty()) {
            spans.remove(0);
        }
        while spans.last().is_some_and(|s| s.text.trim().is_empty()) {
            spans.pop();
        }
        spans
    }

    fn flush(&mut self) {
        let spans = self.take_inline();
        if spans.is_empty() {
            self.html_gap = false;
            return;
        }
        if self.html_gap {
            self.e.gap();
            self.html_gap = false;
        }
        self.e.para(&spans);
    }

    fn flush_heading(&mut self) {
        let spans = self.take_inline();
        let level = self.heading.take().unwrap_or(1);
        if spans.is_empty() {
            return;
        }
        let w = spans_width(&spans);
        self.e.para(&spans);
        if level == 1 {
            let n = w.min(self.e.avail());
            self.e
                .raw_lines(vec![vec![Span::new("─".repeat(n), self.th.rule)]]);
        }
    }

    fn render_table(&mut self, t: Tbl) {
        let th = self.th;
        let ncols = t.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if ncols == 0 {
            return;
        }
        let mut widths = vec![3usize; ncols];
        for r in &t.rows {
            for (i, c) in r.iter().enumerate() {
                widths[i] = widths[i].max(spans_width(c));
            }
        }
        let avail = self.e.avail();
        let overhead = 3 * ncols + 1;
        let mut total: usize = widths.iter().sum::<usize>() + overhead;
        while total > avail {
            let (mi, mw) = widths
                .iter()
                .enumerate()
                .max_by_key(|(_, w)| **w)
                .map(|(i, w)| (i, *w))
                .unwrap();
            if mw <= 6 {
                break;
            }
            widths[mi] -= 1;
            total -= 1;
        }
        let border = |l: &str, m: &str, r: &str| -> Line {
            let mut s = String::from(l);
            for (i, w) in widths.iter().enumerate() {
                s.push_str(&"─".repeat(w + 2));
                s.push_str(if i + 1 == ncols { r } else { m });
            }
            vec![Span::new(s, th.rule)]
        };
        let mut lines: Vec<Line> = vec![border("┌", "┬", "┐")];
        for (ri, row) in t.rows.iter().enumerate() {
            let is_head = ri < t.header_rows;
            let cells: Vec<Vec<Line>> = (0..ncols)
                .map(|ci| {
                    let mut spans = row.get(ci).cloned().unwrap_or_default();
                    if is_head {
                        for s in spans.iter_mut() {
                            s.style = s.style.merge(th.bold);
                        }
                    }
                    let l = wrap(&spans, widths[ci], &[], &[]);
                    if l.is_empty() {
                        vec![Vec::new()]
                    } else {
                        l
                    }
                })
                .collect();
            let h = cells.iter().map(|c| c.len()).max().unwrap_or(1);
            for li in 0..h {
                let mut line: Line = vec![Span::new("│", th.rule)];
                for ci in 0..ncols {
                    let cell = cells[ci].get(li).cloned().unwrap_or_default();
                    let w = spans_width(&cell);
                    let pad = widths[ci].saturating_sub(w);
                    let (l, r) = match t.aligns.get(ci) {
                        Some(Alignment::Right) => (pad, 0),
                        Some(Alignment::Center) => (pad / 2, pad - pad / 2),
                        _ => (0, pad),
                    };
                    line.push(spaces(1 + l));
                    line.extend(cell);
                    line.push(spaces(1 + r));
                    line.push(Span::new("│", th.rule));
                }
                lines.push(line);
            }
            if ri + 1 == t.header_rows && ri + 1 < t.rows.len() {
                lines.push(border("├", "┼", "┤"));
            }
        }
        lines.push(border("└", "┴", "┘"));
        self.e.raw_lines(lines);
    }

    fn run(&mut self, events: Vec<Event>) {
        let th = self.th;
        for idx in 0..events.len() {
            match &events[idx] {
                Event::Start(tag) => match tag {
                    Tag::Paragraph => {
                        self.flush();
                        if self.table.is_none() {
                            self.e.gap();
                        }
                    }
                    Tag::Heading { level, .. } => {
                        self.flush();
                        self.e.gap();
                        self.heading = Some(*level as u8);
                    }
                    Tag::BlockQuote(_) => {
                        self.flush();
                        self.e.gap();
                        self.e.push_seg(
                            SegKind::Quote,
                            vec![Span::new("▎ ", th.quote)],
                            vec![Span::new("▎ ", th.quote)],
                        );
                    }
                    Tag::CodeBlock(kind) => {
                        self.flush();
                        self.e.gap();
                        let lang = match kind {
                            CodeBlockKind::Fenced(l) => {
                                let l = l.to_string();
                                if l.trim().is_empty() {
                                    None
                                } else {
                                    Some(l)
                                }
                            }
                            CodeBlockKind::Indented => None,
                        };
                        self.code = Some((lang, String::new()));
                    }
                    Tag::List(start) => {
                        self.flush();
                        if self.lists.is_empty() {
                            self.e.gap();
                        }
                        self.lists.push((*start, list_is_loose(&events, idx)));
                    }
                    Tag::Item => {
                        self.flush();
                        let depth = self.lists.len();
                        let loose = self.lists.last().is_some_and(|l| l.1);
                        if loose {
                            self.e.gap();
                        }
                        let marker = match self.lists.last_mut() {
                            Some((Some(n), _)) => {
                                let m = format!("{}. ", n);
                                *n += 1;
                                m
                            }
                            _ => match depth {
                                0 | 1 => "• ".to_string(),
                                2 => "◦ ".to_string(),
                                _ => "▪ ".to_string(),
                            },
                        };
                        let w = marker.chars().count();
                        self.e.push_seg(
                            SegKind::Item,
                            vec![Span::new(marker, th.bullet)],
                            vec![spaces(w)],
                        );
                    }
                    Tag::Emphasis => self.italic += 1,
                    Tag::Strong => self.bold += 1,
                    Tag::Strikethrough => self.strike += 1,
                    Tag::Link { dest_url, .. } => {
                        self.links.push((dest_url.to_string(), self.inline.len()));
                    }
                    Tag::Image { .. } => self.image_alt = Some(String::new()),
                    Tag::Table(aligns) => {
                        self.flush();
                        self.e.gap();
                        self.table = Some(Tbl {
                            aligns: aligns.clone(),
                            rows: vec![],
                            cur: vec![],
                            header_rows: 0,
                        });
                    }
                    Tag::TableHead | Tag::TableRow | Tag::TableCell => {}
                    _ => {}
                },
                Event::End(tag) => match tag {
                    TagEnd::Paragraph => {
                        if self.table.is_none() {
                            self.flush();
                        }
                    }
                    TagEnd::Heading(_) => self.flush_heading(),
                    TagEnd::BlockQuote(_) => {
                        self.flush();
                        self.e.pop_seg();
                    }
                    TagEnd::CodeBlock => {
                        if let Some((lang, text)) = self.code.take() {
                            let text = text.trim_end_matches('\n').to_string();
                            let lines = highlight(th, lang.as_deref(), &text);
                            self.e.code(lines);
                        }
                    }
                    TagEnd::List(_) => {
                        self.flush();
                        self.lists.pop();
                    }
                    TagEnd::Item => {
                        self.flush();
                        self.e.pop_seg();
                    }
                    TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
                    TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
                    TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
                    TagEnd::Link => {
                        if let Some((url, i)) = self.links.pop() {
                            let text: String = self.inline[i.min(self.inline.len())..]
                                .iter()
                                .map(|s| s.text.as_str())
                                .collect();
                            let t = text.trim();
                            let bare = url
                                .trim_start_matches("https://")
                                .trim_start_matches("http://")
                                .trim_start_matches("mailto:");
                            if !(url.is_empty() || url.starts_with('#') || t == url || t == bare) {
                                self.inline.push(Span::new(format!(" ({})", url), th.url));
                            }
                        }
                    }
                    TagEnd::Image => {
                        if let Some(alt) = self.image_alt.take() {
                            if !alt.trim().is_empty() {
                                self.inline
                                    .push(Span::new(format!("[{}]", alt.trim()), th.dim));
                            }
                        }
                    }
                    TagEnd::TableHead => {
                        if let Some(t) = self.table.as_mut() {
                            let row = std::mem::take(&mut t.cur);
                            t.rows.push(row);
                            t.header_rows = t.rows.len();
                        }
                    }
                    TagEnd::TableRow => {
                        if let Some(t) = self.table.as_mut() {
                            let row = std::mem::take(&mut t.cur);
                            t.rows.push(row);
                        }
                    }
                    TagEnd::TableCell => {
                        let cell = self.take_inline();
                        if let Some(t) = self.table.as_mut() {
                            t.cur.push(cell);
                        }
                    }
                    TagEnd::Table => {
                        if let Some(t) = self.table.take() {
                            self.render_table(t);
                        }
                    }
                    _ => {}
                },
                Event::Text(t) => {
                    if let Some((_, buf)) = self.code.as_mut() {
                        buf.push_str(t);
                    } else if let Some(alt) = self.image_alt.as_mut() {
                        alt.push_str(t);
                    } else {
                        let st = self.cur_style();
                        self.inline.push(Span::new(t.to_string(), st));
                    }
                }
                Event::Code(t) => {
                    let st = self.cur_style().merge(th.code);
                    self.inline.push(Span::new(t.to_string(), st));
                }
                Event::Html(h) | Event::InlineHtml(h) => {
                    if let Some((_, buf)) = self.code.as_mut() {
                        buf.push_str(h);
                        continue;
                    }
                    let txt = html::strip_tags(h);
                    if txt.trim().is_empty() {
                        if h.to_ascii_lowercase().contains("<br") {
                            self.inline.push(Span::plain("\n"));
                        }
                        continue;
                    }
                    if self.inline.is_empty() {
                        self.html_gap = true;
                    }
                    let st = self.cur_style();
                    self.inline.push(Span::new(txt, st));
                }
                Event::SoftBreak => self.inline.push(Span::plain(" ")),
                Event::HardBreak => self.inline.push(Span::plain("\n")),
                Event::Rule => {
                    self.flush();
                    self.e.gap();
                    self.e.rule();
                }
                Event::TaskListMarker(done) => {
                    let (m, st) = if *done {
                        ("[x] ", th.code)
                    } else {
                        ("[ ] ", th.dim)
                    };
                    self.inline.push(Span::new(m, st));
                }
                _ => {}
            }
        }
        self.flush();
    }
}

pub fn render(src: &str, th: &Theme, width: usize) -> Vec<Line> {
    let src = strip_front_matter(src);
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events: Vec<Event> = Parser::new_ext(src, opts).collect();
    let mut md = Md {
        e: Emit::new(th, width),
        th,
        inline: Vec::new(),
        bold: 0,
        italic: 0,
        strike: 0,
        heading: None,
        links: Vec::new(),
        code: None,
        lists: Vec::new(),
        image_alt: None,
        table: None,
        html_gap: false,
    };
    md.run(events);
    md.e.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{line_text, theme};

    fn r(src: &str, w: usize) -> Vec<String> {
        let th = theme::by_name("fruity").unwrap();
        render(src, &th, w).iter().map(|l| line_text(l)).collect()
    }

    #[test]
    fn headings_paragraphs_lists() {
        let t = r(
            "# Title\n\nSome *em* and **strong** text.\n\n- a\n- b\n  - c\n\n1. one\n2. two\n",
            60,
        );
        let all = t.join("\n");
        assert!(all.contains("Title\n─────"), "{all}");
        assert!(all.contains("Some em and strong text."));
        assert!(all.contains("• a\n• b\n  ◦ c"), "{all}");
        assert!(all.contains("1. one\n2. two"), "{all}");
    }

    #[test]
    fn link_and_code() {
        let t = r(
            "See [site](https://x.y/z) and `code`.\n\n```rust\nfn main() {}\n```\n",
            60,
        )
        .join("\n");
        assert!(t.contains("site (https://x.y/z)"));
        assert!(t.contains(" fn main() {}"));
    }

    #[test]
    fn table_renders_box() {
        let t = r("| a | b |\n|---|--:|\n| 1 | 22 |\n", 40).join("\n");
        assert!(t.contains("┌"), "{t}");
        assert!(t.contains("│ a "), "{t}");
        assert!(t.contains("├"), "{t}");
    }

    #[test]
    fn quote_and_front_matter() {
        let t = r("---\ntitle: x\n---\n> quoted\n> text\n", 40).join("\n");
        assert!(t.contains("▎ quoted text"), "{t}");
        assert!(!t.contains("title: x"));
    }

    #[test]
    fn html_is_cleaned() {
        let t = r(
            "<p align=\"center\"><img src=\"x.png\"></p>\n\nHello <b>x</b>\n",
            40,
        )
        .join("\n");
        assert!(t.contains("Hello x"), "{t}");
        assert!(!t.contains("<p"), "{t}");
    }
}
