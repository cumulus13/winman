//! Shared block emitter: prefix stack (quote bars, list markers), blank-line gaps,
//! paragraphs, code blocks and rules. Used by the Markdown and HTML renderers.

use super::theme::Theme;
use super::wrap::{split_line, wrap};
use super::{spans_width, Line, Span};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SegKind {
    Quote,
    Item,
}

struct Seg {
    kind: SegKind,
    first: Vec<Span>,
    rest: Vec<Span>,
    used: bool,
}

pub struct Emit<'a> {
    pub th: &'a Theme,
    pub width: usize,
    pub out: Vec<Line>,
    segs: Vec<Seg>,
    last_blank: bool,
    no_gap_once: bool,
}

impl<'a> Emit<'a> {
    pub fn new(th: &'a Theme, width: usize) -> Self {
        Emit {
            th,
            width: width.max(20),
            out: Vec::new(),
            segs: Vec::new(),
            last_blank: true,
            no_gap_once: false,
        }
    }

    pub fn push_seg(&mut self, kind: SegKind, first: Vec<Span>, rest: Vec<Span>) {
        self.segs.push(Seg {
            kind,
            first,
            rest,
            used: false,
        });
        if kind == SegKind::Item {
            self.no_gap_once = true;
        }
    }

    pub fn pop_seg(&mut self) {
        self.segs.pop();
    }

    fn first_prefix(&mut self) -> Vec<Span> {
        let mut p = Vec::new();
        for s in self.segs.iter_mut() {
            if s.used {
                p.extend(s.rest.iter().cloned());
            } else {
                p.extend(s.first.iter().cloned());
                s.used = true;
            }
        }
        p
    }

    fn rest_prefix(&self) -> Vec<Span> {
        self.segs
            .iter()
            .flat_map(|s| s.rest.iter().cloned())
            .collect()
    }

    fn blank_prefix(&self) -> Line {
        let mut l: Line = self
            .segs
            .iter()
            .filter(|s| s.kind == SegKind::Quote)
            .flat_map(|s| s.rest.iter().cloned())
            .collect();
        if let Some(last) = l.last_mut() {
            last.text = last.text.trim_end().to_string();
        }
        l
    }

    pub fn avail(&self) -> usize {
        self.width
            .saturating_sub(spans_width(&self.rest_prefix()))
            .max(10)
    }

    /// Ensure a blank line before the next block.
    pub fn gap(&mut self) {
        if self.no_gap_once {
            self.no_gap_once = false;
            return;
        }
        if self.out.is_empty() || self.last_blank {
            return;
        }
        let bp = self.blank_prefix();
        self.out.push(bp);
        self.last_blank = true;
    }

    fn pushed(&mut self) {
        self.last_blank = false;
        self.no_gap_once = false;
    }

    pub fn para(&mut self, spans: &[Span]) {
        let first = self.first_prefix();
        let rest = self.rest_prefix();
        let lines = wrap(spans, self.width, &first, &rest);
        if lines.is_empty() {
            return;
        }
        self.out.extend(lines);
        self.pushed();
    }

    /// Already laid-out lines (tables, etc.), each prefixed.
    pub fn raw_lines(&mut self, lines: Vec<Line>) {
        for (i, l) in lines.into_iter().enumerate() {
            let mut row = if i == 0 {
                self.first_prefix()
            } else {
                self.rest_prefix()
            };
            row.extend(l);
            self.out.push(row);
        }
        self.pushed();
    }

    pub fn code(&mut self, lines: Vec<Line>) {
        let cb = self.th.code_block;
        let avail = self.avail();
        let inner = avail.saturating_sub(2).max(8);
        let mut rows: Vec<Line> = Vec::new();
        for l in lines {
            for sub in split_line(&l, inner) {
                let w = spans_width(&sub);
                let mut row: Line = vec![Span::new(" ", cb)];
                row.extend(sub);
                row.push(Span::new(" ".repeat(inner.saturating_sub(w) + 1), cb));
                rows.push(row);
            }
        }
        if rows.is_empty() {
            return;
        }
        self.raw_lines(rows);
    }

    pub fn rule(&mut self) {
        let n = self.avail().min(72);
        self.raw_lines(vec![vec![Span::new("─".repeat(n), self.th.rule)]]);
    }
}
