pub fn changed_rows(
    old: Option<usize>,
    new: Option<usize>,
    count: usize,
) -> impl Iterator<Item = usize> {
    [old.filter(|_| old != new), new.filter(|_| old != new)]
        .into_iter()
        .flatten()
        .filter(move |&index| index < count)
}

pub fn keyboard_row(rows: &[usize], current: Option<usize>, key: &str) -> Option<usize> {
    match key {
        "home" => rows.first().copied(),
        "end" => rows.last().copied(),
        "up" => current
            .and_then(|row| rows.iter().rev().find(|&&index| index < row))
            .or_else(|| rows.first())
            .copied(),
        "down" => match current {
            Some(row) => rows
                .iter()
                .find(|&&index| index > row)
                .or_else(|| rows.last())
                .copied(),
            None => rows.first().copied(),
        },
        _ => None,
    }
}

pub fn history_min_width(graph_width: f32) -> f32 {
    // Graph routing is never compressed; keep room for the subject and metadata.
    // Keep a readable subject even with ref badges, date, author and hash.
    graph_width + 650.0
}

/// Signed horizontal/vertical directions of an isolated two-way bend.
pub fn rounded_turn(bits: u8) -> Option<(i8, i8)> {
    match bits {
        5 => Some((-1, -1)),
        6 => Some((-1, 1)),
        9 => Some((1, -1)),
        10 => Some((1, 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_with_changed_expansion_are_remeasured() {
        assert_eq!(changed_rows(None, Some(8), 10).collect::<Vec<_>>(), [8]);
        assert_eq!(
            changed_rows(Some(8), Some(2), 10).collect::<Vec<_>>(),
            [8, 2]
        );
        assert_eq!(changed_rows(Some(2), None, 10).collect::<Vec<_>>(), [2]);
        assert_eq!(changed_rows(Some(2), Some(2), 10).count(), 0);
        assert_eq!(changed_rows(Some(8), Some(1), 3).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn keyboard_history_skips_connector_rows_and_clamps_at_ends() {
        let rows = [0, 3, 7];
        assert_eq!(keyboard_row(&rows, None, "down"), Some(0));
        assert_eq!(keyboard_row(&rows, Some(3), "up"), Some(0));
        assert_eq!(keyboard_row(&rows, Some(3), "down"), Some(7));
        assert_eq!(keyboard_row(&rows, Some(7), "down"), Some(7));
        assert_eq!(keyboard_row(&rows, Some(3), "home"), Some(0));
        assert_eq!(keyboard_row(&rows, Some(3), "end"), Some(7));
        assert_eq!(keyboard_row(&[], None, "down"), None);
    }

    #[test]
    fn rounds_only_two_way_turns_never_markers_or_crossings() {
        assert_eq!(rounded_turn(1 | 4), Some((-1, -1)));
        assert_eq!(rounded_turn(2 | 8), Some((1, 1)));
        assert_eq!(rounded_turn(1 | 8), Some((1, -1)));
        assert_eq!(rounded_turn(2 | 4), Some((-1, 1)));
        for flags in [0, 3, 12, 1 | 2 | 8, 1 | 4 | 16, 2 | 8 | 32, 15 | 64] {
            assert_eq!(rounded_turn(flags), None);
        }
    }

    #[test]
    fn keeps_the_subject_column_available_with_many_lanes() {
        assert_eq!(history_min_width(22.0), 672.0);
        assert_eq!(history_min_width(918.0), 1568.0);
    }
}
