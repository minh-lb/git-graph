use std::io::{self, Write};

use crate::{
    cli::DisplayOptions,
    domain::{BoundaryReason, History},
    graph::{Cell, Row, RowKind, model::Layout},
};

pub fn write_graph(
    mut out: impl Write,
    history: &History,
    layout: &Layout,
    rows: &[Row],
    display: DisplayOptions,
) -> io::Result<()> {
    if rows.is_empty() {
        writeln!(out, "No commits in this scope.")?;
        return out.flush();
    }

    let labels = Labels::new(history);

    for row in rows {
        write_row(&mut out, history, layout, row, display, &labels)?;
        writeln!(out)?;
    }
    if history.truncated
        && !layout
            .ends
            .iter()
            .any(|end| end.reason == BoundaryReason::Limit)
    {
        writeln!(out, "[history limit: more commits omitted]")?;
    }
    out.flush()
}

pub(crate) struct Labels {
    lengths: Vec<usize>,
    refs: Vec<Vec<usize>>,
}

impl Labels {
    pub(crate) fn new(history: &History) -> Self {
        let lengths = prefix_lengths(history);
        let mut refs = vec![Vec::new(); history.commits.len()];
        for (offset, reference) in history.refs.iter().enumerate() {
            if let Some(&commit) = history.index.get(&reference.target) {
                refs[commit].push(offset);
            }
        }
        Self { lengths, refs }
    }

    pub(crate) fn hash<'a>(&self, index: usize, id: &'a crate::domain::ObjectId) -> &'a str {
        &id.as_str()[..self.lengths[index]]
    }

    pub(crate) fn references<'a>(
        &'a self,
        history: &'a History,
        index: usize,
    ) -> impl ExactSizeIterator<Item = (&'a crate::domain::RefKind, std::borrow::Cow<'a, str>)>
    {
        self.refs[index].iter().map(|&offset| {
            let reference = &history.refs[offset];
            let full = &reference.name;
            let name = full
                .strip_prefix(b"refs/heads/")
                .or_else(|| full.strip_prefix(b"refs/tags/"))
                .or_else(|| full.strip_prefix(b"refs/remotes/"))
                .unwrap_or(full);
            (&reference.kind, String::from_utf8_lossy(name))
        })
    }
}

pub(crate) fn write_row(
    mut out: impl Write,
    history: &History,
    layout: &Layout,
    row: &Row,
    display: DisplayOptions,
    labels: &Labels,
) -> io::Result<()> {
    for (lane, cell) in row.cells.iter().enumerate() {
        let glyph = cell.glyph(display.ascii);
        if display.color && !matches!(cell, Cell::Empty | Cell::Crossing | Cell::Horizontal) {
            write!(out, "\x1b[{}m{}\x1b[0m", 31 + lane % 6, glyph)?;
        } else {
            write!(out, "{glyph}")?;
        }
    }
    match row.kind {
        RowKind::Commit(index) => {
            let commit = &history.commits[index];
            write!(out, " {}", labels.hash(index, &commit.id))?;
            for (_, name) in labels.references(history, index) {
                write!(out, " [{}]", safe_line(&name, 200))?;
            }
            write!(out, " {}", safe_line(&commit.subject, 400))?;
        }
        RowKind::Boundary => {
            for (lane, cell) in row.cells.iter().enumerate() {
                let Cell::Boundary(index) = cell else {
                    continue;
                };
                let end = &layout.ends[*index];
                let reason = match end.reason {
                    BoundaryReason::Limit => "history limit",
                    BoundaryReason::Shallow => "shallow history",
                    BoundaryReason::Unavailable => "unavailable parent",
                };
                write!(out, " [lane {}: {reason}", lane + 1)?;
                if let Some(target) = &end.target {
                    write!(out, " {target}")?;
                }
                write!(out, "]")?;
            }
        }
        RowKind::Connector => {}
    }
    Ok(())
}

fn prefix_lengths(history: &History) -> Vec<usize> {
    let mut lengths = vec![7; history.commits.len()];
    let mut sorted: Vec<_> = history
        .commits
        .iter()
        .enumerate()
        .map(|(index, commit)| (commit.id.as_str(), index))
        .collect();
    sorted.sort_unstable();
    for pair in sorted.windows(2) {
        let [(left, a), (right, b)] = pair else {
            unreachable!()
        };
        let common = left
            .bytes()
            .zip(right.bytes())
            .take_while(|(l, r)| l == r)
            .count();
        lengths[*a] = lengths[*a].max(common + 1);
        lengths[*b] = lengths[*b].max(common + 1);
    }
    lengths
}

/// Single-line display of untrusted text, including Git references and errors.
pub fn safe_line(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut safe: String = chars.by_ref().take(limit).map(|c| {
        if c.is_control() || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            '�'
        } else {
            c
        }
    }).collect();
    if chars.next().is_some() {
        safe.push('…');
    }
    safe
}
