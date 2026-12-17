use crate::{
    domain::{ObjectFormat, ObjectId, RefKind, Reference, Scope},
    scope::Picker,
};

fn reference(name: &[u8], kind: RefKind) -> Reference {
    Reference {
        name: name.to_vec(),
        kind,
        target: ObjectId::parse(&"7".repeat(40), ObjectFormat::Sha1).unwrap(),
    }
}

#[test]
fn scope_picker_filters_exact_local_and_remote_choices_without_tags() {
    let refs = [
        reference(b"refs/heads/main", RefKind::Local),
        reference(b"refs/remotes/origin/main", RefKind::Remote),
        reference(b"refs/tags/main", RefKind::Tag),
    ];
    let mut picker = Picker::new(&refs, &Scope::Head);
    assert_eq!(picker.selected(), Some(Scope::Head));
    for c in "MAIN".chars() {
        picker.push(c);
    }
    assert_eq!(picker.visible(8).count(), 2);
    assert_eq!(
        picker.selected(),
        Some(Scope::Branch("refs/heads/main".into()))
    );
    picker.move_by(1);
    assert_eq!(
        picker.selected(),
        Some(Scope::Branch("refs/remotes/origin/main".into()))
    );
    picker.push('!');
    assert_eq!(picker.selected(), None);
    picker.pop();
    assert_eq!(picker.visible(8).count(), 2);
}

#[test]
fn scope_picker_marks_the_committed_branch_and_retains_os_native_bytes() {
    let name = b"refs/heads/nonutf-\xff";
    let refs = [reference(name, RefKind::Local)];
    let scope = Scope::Branch(name.to_vec());
    let picker = Picker::new(&refs, &scope);
    assert_eq!(picker.selected(), Some(scope));
    assert!(
        picker
            .visible(8)
            .any(|(_, active, label)| active && label.contains("nonutf"))
    );
}
