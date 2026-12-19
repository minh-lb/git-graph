use git_graph::{desktop::RepositoryView, git::process::GitRunner};
use std::{path::Path, process::Command};

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn opens_real_history_filters_by_loaded_branch_and_reads_selected_patch() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(dir.join("README.md"), "first\n").unwrap();
    git(dir, &["add", "README.md"]);
    git(dir, &["commit", "-qm", "initial"]);
    git(dir, &["branch", "base"]);
    std::fs::write(dir.join("README.md"), "second\n").unwrap();
    git(dir, &["commit", "-qam", "edit"]);
    let runner = GitRunner::resolve_desktop().unwrap();
    let repository = RepositoryView::open(&runner, dir).unwrap();
    let edit = repository
        .view
        .commits
        .iter()
        .find(|row| row.subject == "edit")
        .unwrap();
    let detail = repository.detail(&runner, &edit.id).unwrap();
    assert_eq!(detail.files[0].path, "README.md");
    assert!(
        repository
            .patch(&runner, &edit.id, 0)
            .unwrap()
            .text
            .contains("+second")
    );
    let base = repository
        .view
        .refs
        .iter()
        .position(|reference| reference.name == "base")
        .unwrap();
    let scoped = repository.branch(&runner, Some(base)).unwrap();
    assert_eq!(scoped.view.head, "main");
    assert_eq!(scoped.view.commits.len(), 1);
    assert!(scoped.detail(&runner, &edit.id).is_err());
    assert!(
        !scoped
            .origin(&runner, true)
            .unwrap()
            .view
            .commits
            .is_empty()
    );
}
