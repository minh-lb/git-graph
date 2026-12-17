use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::{
    cli::DisplayOptions,
    domain::RefKind,
    graph::{Cell, Row},
    plain::{Labels, safe_line},
    snapshot::Snapshot,
};

pub(crate) struct Columns {
    graph: usize,
    subject: usize,
    author: usize,
    hash: usize,
}

impl Columns {
    pub(crate) fn new(width: u16, lanes: usize, longest_hash: usize) -> Self {
        let width = usize::from(width);
        let graph = lanes.saturating_add(2).max(7);
        let author = if width >= 79 { 15 } else { 0 };
        // Omit a hash column instead of presenting a non-unique partial prefix.
        let hash = if longest_hash <= 16 && width >= 40 + longest_hash {
            longest_hash.max(7) + 1
        } else {
            0
        };
        let subject = width
            .saturating_sub(graph + hash + if author == 0 { 0 } else { author + 11 })
            .max(24);
        Self {
            graph,
            subject,
            author,
            hash,
        }
    }

    pub(crate) fn heading(&self) -> Line<'static> {
        self.commit_line(
            vec![Span::raw(fit("Graph", self.graph))],
            vec![Span::raw(fit("Commit message", self.subject))],
            "Author",
            "Date",
            "Hash",
        )
    }

    pub(crate) fn commit(
        &self,
        snapshot: &Snapshot,
        row: &Row,
        index: usize,
        labels: &Labels,
        display: DisplayOptions,
    ) -> Line<'static> {
        let commit = &snapshot.history.commits[index];
        let mut graph = glyphs(row, display);
        graph.push(Span::raw(
            " ".repeat(self.graph.saturating_sub(row.cells.len())),
        ));
        let mut subject = Vec::new();
        let mut available = self.subject;
        let mut refs = labels.references(&snapshot.history, index);
        if let Some((kind, name)) = refs.next() {
            let raw = format!("[{}]", clipped(&name, 20));
            let count = if refs.len() > 0 {
                format!(" +{}", refs.len())
            } else {
                String::new()
            };
            let label = format!("{raw}{count} ");
            let width = label.width();
            if width + 8 < available {
                let style = if display.color {
                    Style::new()
                        .fg(match kind {
                            RefKind::Local => Color::Cyan,
                            RefKind::Remote => Color::LightBlue,
                            RefKind::Tag => Color::Yellow,
                        })
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::new().add_modifier(Modifier::BOLD)
                };
                subject.push(Span::styled(label, style));
                available -= width;
            }
        }
        subject.push(Span::raw(fit(&commit.subject, available.saturating_sub(1))));
        subject.push(Span::raw(" "));
        self.commit_line(
            graph,
            subject,
            &commit.author,
            &commit.authored_at.format("%Y-%m-%d").to_string(),
            labels.hash(index, &commit.id),
        )
    }

    fn commit_line(
        &self,
        mut graph: Vec<Span<'static>>,
        subject: Vec<Span<'static>>,
        author: &str,
        date: &str,
        hash: &str,
    ) -> Line<'static> {
        graph.extend(subject);
        if self.author != 0 {
            graph.push(Span::raw(format!("{} ", fit(author, self.author - 1))));
            graph.push(Span::raw(format!("{} ", fit(date, 10))));
        }
        if self.hash != 0 {
            graph.push(Span::raw(fit(hash, self.hash)));
        }
        Line::from(graph)
    }
}

pub(crate) fn glyphs(row: &Row, display: DisplayOptions) -> Vec<Span<'static>> {
    row.cells
        .iter()
        .enumerate()
        .map(|(lane, cell)| {
            let glyph = Span::raw(cell.glyph(display.ascii).to_string());
            if display.color && !matches!(cell, Cell::Empty | Cell::Crossing | Cell::Horizontal) {
                glyph.style(Style::new().fg(Color::Indexed(1 + (lane % 6) as u8)))
            } else {
                glyph
            }
        })
        .collect()
}

fn clipped(text: &str, width: usize) -> String {
    let clean = safe_line(text, 400);
    if clean.width() <= width {
        return clean;
    }
    if width == 0 {
        return String::new();
    }
    let mut room = width - 1;
    let mut out = String::new();
    for grapheme in clean.graphemes(true) {
        let width = grapheme.width();
        if width > room {
            break;
        }
        out.push_str(grapheme);
        room -= width;
    }
    out.push('…');
    out
}

fn fit(text: &str, width: usize) -> String {
    let mut out = clipped(text, width);
    out.push_str(&" ".repeat(width.saturating_sub(out.width())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_show_metadata_when_wide_and_preserve_compact_message_space() {
        let wide = Columns::new(90, 3, 7);
        let heading = wide.heading();
        assert_eq!(heading.width(), 90);
        let text = heading.to_string();
        assert!(text.starts_with("Graph  Commit message"));
        assert!(text.contains("Author") && text.contains("Date") && text.contains("Hash"));
        let compact = Columns::new(59, 3, 7);
        assert_eq!(compact.heading().width(), 59);
        assert!(!compact.heading().to_string().contains("Author"));
    }

    #[test]
    fn padding_does_not_split_graphemes_or_display_terminal_controls() {
        assert_eq!(fit("Việt 界", 6), "Việt …");
        assert_eq!(fit("e\u{301}abc", 3), "e\u{301}a…");
        assert!(!fit("one\x1btwo", 12).contains('\x1b'));
        assert!(
            !Columns::new(120, 100, 32)
                .heading()
                .to_string()
                .contains("Hash")
        );
    }
}
