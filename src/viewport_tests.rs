use crate::{graph::RowKind, viewport::Viewport};

#[test]
fn keyboard_and_click_skip_connector_and_boundary_rows() {
    let kinds = [
        RowKind::Commit(0),
        RowKind::Connector,
        RowKind::Commit(1),
        RowKind::Connector,
        RowKind::Commit(2),
        RowKind::Boundary,
    ];
    let mut view = Viewport::new(&kinds);
    view.resize(3);
    assert_eq!(view.selected(), Some(0));
    view.offset_selection(1);
    assert_eq!(view.selected(), Some(1));
    view.click(1);
    assert_eq!(view.selected(), Some(1));
    view.offset_selection(1);
    assert_eq!(view.selected(), Some(2));
    assert_eq!(view.top(), 2);
    view.click(0);
    assert_eq!(view.selected(), Some(1));
}

#[test]
fn zero_height_and_resize_preserve_selection_and_clamp_scroll() {
    let kinds = (0..20).map(RowKind::Commit).collect::<Vec<_>>();
    let mut view = Viewport::new(&kinds);
    view.resize(5);
    view.offset_selection(isize::MAX);
    assert_eq!(view.selected(), Some(19));
    assert_eq!(view.top(), 15);
    view.resize(0);
    view.click(0);
    assert_eq!(view.selected(), Some(19));
    view.resize(40);
    assert_eq!(view.selected(), Some(19));
    assert_eq!(view.top(), 0);
    view.offset_selection(isize::MIN);
    assert_eq!(view.selected(), Some(0));
}

#[test]
fn empty_view_stays_unselected_on_any_input() {
    let mut view = Viewport::new(&[]);
    view.resize(10);
    view.click(0);
    view.offset_selection(10);
    assert_eq!(view.selected(), None);
    assert_eq!(view.top(), 0);
}

#[test]
fn filtering_keeps_row_coordinates_and_makes_nonmatches_unselectable() {
    let kinds = [
        RowKind::Commit(0),
        RowKind::Connector,
        RowKind::Commit(1),
        RowKind::Commit(2),
    ];
    let mut view = Viewport::filtered(&kinds, &[true, false, true]);
    view.resize(4);
    view.click(2);
    assert_eq!(view.selected(), Some(0));
    view.offset_selection(1);
    assert_eq!(view.selected(), Some(2));
    view.click(0);
    view.click(3);
    assert_eq!(view.selected(), Some(2));
    let mut empty = Viewport::filtered(&kinds, &[false, false, false]);
    empty.resize(4);
    empty.click(0);
    assert_eq!(empty.selected(), None);
}
