pub fn normalize(query: &str) -> String {
    query.trim().to_lowercase()
}

pub fn contains<'a>(fields: impl IntoIterator<Item = &'a str>, query: &str) -> bool {
    !query.is_empty()
        && fields
            .into_iter()
            .any(|text| text.to_lowercase().contains(query))
}

pub fn next_match(hits: &[usize], current: Option<usize>, reverse: bool) -> Option<usize> {
    if reverse {
        current
            .and_then(|row| hits.iter().rev().find(|&&hit| hit < row))
            .or_else(|| hits.last())
            .copied()
    } else {
        current
            .and_then(|row| hits.iter().find(|&&hit| hit > row))
            .or_else(|| hits.first())
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_and_previous_wrap_without_selecting_graph_only_rows() {
        let hits = [2, 7, 11];
        assert_eq!(next_match(&hits, None, false), Some(2));
        assert_eq!(next_match(&hits, None, true), Some(11));
        assert_eq!(next_match(&hits, Some(11), false), Some(2));
        assert_eq!(next_match(&hits, Some(2), true), Some(11));
        assert_eq!(next_match(&hits, Some(8), false), Some(11));
        assert_eq!(next_match(&hits, Some(8), true), Some(7));
        assert_eq!(next_match(&[], Some(2), false), None);
    }

    #[test]
    fn matches_each_field_by_trimmed_case_insensitive_substring() {
        let fields = [
            "aBc12",
            "Tối Ưu",
            "Minh",
            "minh@example.test",
            "origin/topic",
        ];
        assert!(contains(fields, &normalize(" BC1 ")));
        assert!(contains(fields, &normalize("tối ưu")));
        assert!(contains(fields, &normalize("example")));
        assert!(contains(fields, &normalize("ORIGIN/TOPIC")));
        assert!(!contains(fields, &normalize("   ")));
        assert!(!contains(fields, &normalize("not present")));
    }
}
