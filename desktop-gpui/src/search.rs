pub fn normalize(query: &str) -> String {
    query.trim().to_lowercase()
}

pub fn contains<'a>(fields: impl IntoIterator<Item = &'a str>, query: &str) -> bool {
    !query.is_empty()
        && fields
            .into_iter()
            .any(|text| text.to_lowercase().contains(query))
}

pub struct SearchFilter {
    query: String,
    author: String,
    from: Option<chrono::NaiveDate>,
    through: Option<chrono::NaiveDate>,
}

impl SearchFilter {
    pub fn new(query: &str, author: &str, from: &str, through: &str) -> Result<Self, &'static str> {
        fn parse(value: &str) -> Result<Option<chrono::NaiveDate>, &'static str> {
            let value = value.trim();
            if value.is_empty() {
                return Ok(None);
            }
            let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .map_err(|_| "Enter a valid date (YYYY-MM-DD).")?;
            if date.format("%Y-%m-%d").to_string() != value {
                return Err("Enter a valid date (YYYY-MM-DD).");
            }
            Ok(Some(date))
        }
        let from = parse(from)?;
        let through = parse(through)?;
        if matches!((from, through), (Some(a), Some(b)) if a > b) {
            return Err("The end date must not precede the start date.");
        }
        Ok(Self {
            query: normalize(query),
            author: normalize(author),
            from,
            through,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.query.is_empty()
            && self.author.is_empty()
            && self.from.is_none()
            && self.through.is_none()
    }

    pub fn matches<'a>(
        &self,
        fields: impl IntoIterator<Item = &'a str>,
        authors: impl IntoIterator<Item = &'a str>,
        date: &str,
    ) -> bool {
        if !self.query.is_empty() && !contains(fields, &self.query)
            || !self.author.is_empty() && !contains(authors, &self.author)
        {
            return false;
        }
        if self.from.is_none() && self.through.is_none() {
            return true;
        }
        let Ok(date) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
            return false;
        };
        self.from.is_none_or(|from| date >= from)
            && self.through.is_none_or(|through| date <= through)
    }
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
    fn filters_author_and_inclusive_date_bounds_without_requiring_query() {
        let filter = SearchFilter::new("", " MINH ", "2026-01-01", "2026-12-31").unwrap();
        assert!(filter.matches(["subject"], ["Minh", "a@example.test"], "2026-01-01"));
        assert!(filter.matches(["subject"], ["Minh", "a@example.test"], "2026-12-31"));
        assert!(!filter.matches(["subject"], ["Other", "b@example.test"], "2026-06-01"));
        assert!(!filter.matches(["subject"], ["Minh", "a@example.test"], "2027-01-01"));
        assert!(SearchFilter::new("", "", "2026-02-30", "").is_err());
        assert!(SearchFilter::new("", "", "2026-12-31", "2026-01-01").is_err());
        assert!(SearchFilter::new("", "", "", "").unwrap().is_empty());
    }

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
