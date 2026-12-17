use crate::criteria::{Filter, Search, Text};
use chrono::NaiveDate;

#[test]
fn inclusive_dates_and_case_folded_author_combine_with_and() {
    let filter = Filter::parse("ÐỘI", "2026-06-01", "2026-06-03").unwrap();
    let first = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
    let last = NaiveDate::from_ymd_opt(2026, 6, 3).unwrap();
    assert!(filter.matches("Ðội Builder", "fixture@example.invalid", first));
    assert!(filter.matches("Fixture", "ðội@example.invalid", last));
    assert!(!filter.matches("Fixture", "fixture@example.invalid", first));
    assert!(!filter.matches(
        "Ðội Builder",
        "fixture@example.invalid",
        last.succ_opt().unwrap()
    ));
    assert!(Filter::parse("", "2026-6-01", "").is_err());
    assert!(Filter::parse("", "2026-06-05", "2026-06-01").is_err());
    assert!(Filter::parse("", "", "2026-02-30").is_err());
}

#[test]
fn matches_wrap_and_empty_search_has_no_destination() {
    let search = Search::from_hits(vec![1, 4, 8]);
    assert_eq!(search.step(Some(8), false), Some(1));
    assert_eq!(search.step(Some(1), true), Some(8));
    assert_eq!(search.step(Some(5), false), Some(8));
    assert_eq!(search.step(Some(5), true), Some(4));
    assert_eq!(Search::default().step(Some(1), false), None);
}

#[test]
fn editor_moves_and_deletes_at_unicode_scalar_boundaries() {
    let mut text = Text::new("abễ");
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for key in [
        KeyCode::Left,
        KeyCode::Delete,
        KeyCode::Left,
        KeyCode::Char('ú'),
        KeyCode::Backspace,
    ] {
        text.edit(KeyEvent::new(key, KeyModifiers::NONE));
    }
    assert_eq!(text.value(), "ab");
    assert_eq!(text.display(true), "a|b");
}
