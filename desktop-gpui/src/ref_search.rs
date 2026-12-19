pub fn matches(name: &str, query: &str) -> bool {
    query.is_empty() || name.to_lowercase().contains(query)
}

pub fn single_branch<'a>(
    refs: impl IntoIterator<Item = (usize, &'a str, &'a str)>,
    query: &str,
) -> Option<usize> {
    if query.is_empty() {
        return None;
    }
    let mut candidates = refs
        .into_iter()
        .filter_map(|(index, kind, name)| (kind != "tag" && matches(name, query)).then_some(index));
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_visible_refs_without_reindexing() {
        let refs = [(0, "main"), (4, "origin/topic"), (8, "release/Ứng Dụng")];
        let query = super::super::search::normalize(" ỨNG DỤNG ");
        assert_eq!(
            refs.iter()
                .filter(|(_, name)| matches(name, &query))
                .map(|(index, _)| *index)
                .collect::<Vec<_>>(),
            [8]
        );
        assert!(refs.iter().all(|(_, name)| matches(name, "")));
    }

    #[test]
    fn enter_requires_exactly_one_non_tag_match_and_a_nonempty_query() {
        let refs = [
            (0, "branch", "main"),
            (3, "remote", "origin/maintenance"),
            (5, "tag", "release"),
            (7, "branch", "topic"),
        ];
        assert_eq!(single_branch(refs, "origin/main"), Some(3));
        assert_eq!(single_branch(refs, "main"), None);
        assert_eq!(single_branch(refs, ""), None);
        assert_eq!(single_branch(refs, "release"), None);
    }
}
