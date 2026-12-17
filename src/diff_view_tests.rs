use crate::{
    diff_view::View,
    domain::{ObjectFormat, ObjectId},
    git::diff::{Base, ChangedFile, Patch},
};

#[test]
fn file_selection_discards_old_patch_scroll_and_rejects_stale_file() {
    let mut view = View::new(
        ObjectId::parse(&"c".repeat(40), ObjectFormat::Sha1).unwrap(),
        Base::Root,
    );
    view.files = Some(vec![
        ChangedFile {
            status: "A".into(),
            old: None,
            path: b"alpha".to_vec(),
        },
        ChangedFile {
            status: "A".into(),
            old: None,
            path: b"beta".to_vec(),
        },
    ]);
    view.scroll = 15;
    assert!(view.move_file(1, 2));
    assert_eq!(view.selected, 1);
    assert_eq!(view.scroll, 0);
    assert!(!view.accept_patch(
        0,
        Patch {
            text: "old".into(),
            binary: false,
            truncated: false
        }
    ));
    assert!(view.accept_patch(
        1,
        Patch {
            text: "current".into(),
            binary: false,
            truncated: false
        }
    ));
}

#[test]
fn filename_label_preserves_meaning_of_rename_and_unsafe_path_bytes() {
    let label = crate::diff_view::file_label(&ChangedFile {
        status: "R100".into(),
        old: Some(b"old\tname".to_vec()),
        path: b"new\n\xff".to_vec(),
    });
    assert_eq!(label, r"R100 old\tname → new\n\xff");
}
