use std::collections::BTreeSet;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_changes_without_losing_raw_selection_indices() {
        let raw = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -2,2 +2,3 @@\n same\n-old\n+new\n+extra\n\\ No newline at end of file\n@@ -8 +9 @@\n-old again\n+new again\n";
        let rows = DiffRows::new(raw);
        assert_eq!(
            rows.split,
            vec![
                Row::Full(0),
                Row::Full(1),
                Row::Full(2),
                Row::Full(3),
                Row::Pair(Some(4), Some(4)),
                Row::Pair(Some(5), Some(6)),
                Row::Pair(None, Some(7)),
                Row::Full(8),
                Row::Full(9),
                Row::Pair(Some(10), Some(11)),
            ],
        );
        assert_eq!(rows.lines[7], "+extra");
        assert_eq!(rows.split_measure_index(), Some(4));
    }

    #[test]
    fn hunk_selection_toggles_only_valid_raw_changes() {
        let rows = DiffRows::new(
            "diff --git a/f b/f\nindex 01..02 100644\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-old\n+new\n@@ -9 +9 @@\n-before\n+after\n",
        );
        let selectable = [5, 6, 8, 9].into_iter().collect();
        let mut selected = [5, 9].into_iter().collect();
        assert_eq!(rows.hunk_changes(4, &selectable), vec![5, 6]);
        assert!(rows.toggle_hunk(4, &selectable, &mut selected));
        assert_eq!(selected, [5, 6, 9].into_iter().collect());
        assert!(rows.toggle_hunk(4, &selectable, &mut selected));
        assert_eq!(selected, [9].into_iter().collect());
        assert!(!rows.toggle_hunk(3, &selectable, &mut selected));
        assert!(!rows.toggle_hunk(7, &Default::default(), &mut selected));
        assert_eq!(selected, [9].into_iter().collect());
    }

    #[test]
    fn keeps_hunk_active_after_a_no_newline_note() {
        let rows = DiffRows::new("@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n");
        assert_eq!(
            rows.split,
            vec![
                Row::Full(0),
                Row::Pair(Some(1), None),
                Row::Full(2),
                Row::Pair(None, Some(3)),
            ]
        );
    }

    #[test]
    fn does_not_interpret_file_metadata_or_exhausted_hunks_as_changes() {
        let rows = DiffRows::new("--- a/f\n+++ b/f\n@@ -0,0 +1 @@\n+\n--- a/g\n+++ b/g\n");
        assert_eq!(
            rows.split,
            vec![
                Row::Full(0),
                Row::Full(1),
                Row::Full(2),
                Row::Pair(None, Some(3)),
                Row::Full(4),
                Row::Full(5),
            ],
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Full(usize),
    Pair(Option<usize>, Option<usize>),
}

pub struct DiffRows {
    pub lines: Vec<String>,
    pub split: Vec<Row>,
    pub widest: Option<usize>,
    pub columns: usize,
}

impl DiffRows {
    pub fn hunk_changes(&self, header: usize, selectable: &BTreeSet<usize>) -> Vec<usize> {
        if self
            .lines
            .get(header)
            .and_then(|line| hunk_lengths(line))
            .is_none()
        {
            return Vec::new();
        }
        let start = header + 1;
        let end = self.lines[start..]
            .iter()
            .position(|line| line.starts_with("@@ ") || line.starts_with("diff --git "))
            .map_or(self.lines.len(), |offset| start + offset);
        selectable.range(start..end).copied().collect()
    }

    pub fn toggle_hunk(
        &self,
        header: usize,
        selectable: &BTreeSet<usize>,
        selected: &mut BTreeSet<usize>,
    ) -> bool {
        let changes = self.hunk_changes(header, selectable);
        if changes.is_empty() {
            return false;
        }
        if changes.iter().all(|index| selected.contains(index)) {
            for index in changes {
                selected.remove(&index);
            }
        } else {
            selected.extend(changes);
        }
        true
    }

    pub fn split_measure_index(&self) -> Option<usize> {
        self.split
            .iter()
            .position(|row| matches!(row, Row::Pair(..)))
    }

    pub fn new(text: &str) -> Self {
        let lines: Vec<_> = text.split_terminator('\n').map(str::to_owned).collect();
        let widest = lines
            .iter()
            .enumerate()
            .max_by_key(|(_, line)| line.len())
            .map(|(index, _)| index);
        let columns = widest.map_or(0, |index| lines[index].len());
        let mut split = Vec::new();
        let (mut old, mut new) = (0, 0);
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        let flush = |split: &mut Vec<Row>, left: &mut Vec<_>, right: &mut Vec<_>| {
            split.extend(
                (0..left.len().max(right.len()))
                    .map(|index| Row::Pair(left.get(index).copied(), right.get(index).copied())),
            );
            left.clear();
            right.clear();
        };
        for (index, line) in lines.iter().enumerate() {
            match line.as_bytes().first() {
                Some(b'-') if old > 0 => {
                    old -= 1;
                    removed.push(index);
                    continue;
                }
                Some(b'+') if new > 0 => {
                    new -= 1;
                    added.push(index);
                    continue;
                }
                _ => (),
            }
            // A no-newline note can follow the removed line before its paired
            // addition. Flush in that case so the note stays in patch order.
            flush(&mut split, &mut removed, &mut added);
            if line.starts_with(' ') && old > 0 && new > 0 {
                old -= 1;
                new -= 1;
                split.push(Row::Pair(Some(index), Some(index)));
            } else {
                if !line.starts_with("\\ ") {
                    (old, new) = hunk_lengths(line).unwrap_or((0, 0));
                }
                split.push(Row::Full(index));
            }
        }
        flush(&mut split, &mut removed, &mut added);
        Self {
            lines,
            split,
            widest,
            columns,
        }
    }
}

fn hunk_lengths(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.strip_prefix("@@ ")?.splitn(4, ' ');
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    if parts.next()? != "@@" {
        return None;
    }
    fn length(range: &str) -> Option<usize> {
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        start.parse::<usize>().ok()?;
        count.parse().ok()
    }
    Some((length(old)?, length(new)?))
}
