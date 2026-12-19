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

pub fn history_min_width(graph_width: f32) -> f32 {
    // Graph routing is never compressed; keep room for the subject and metadata.
    graph_width + 430.0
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
    fn keeps_the_subject_column_available_with_many_lanes() {
        assert_eq!(history_min_width(22.0), 452.0);
        assert_eq!(history_min_width(918.0), 1348.0);
    }
}
