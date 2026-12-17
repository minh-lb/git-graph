use std::{fs, path::Path, process::Command};

use git_graph::{explorer::Explorer, git::process::GitRunner};

fn git(path: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn explores_a_merge_and_reads_only_selected_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-b", "main"]);
    git(path, &["config", "user.name", "Demo"]);
    git(path, &["config", "user.email", "demo@example.invalid"]);
    let runner = GitRunner::resolve().unwrap();
    assert!(
        Explorer::open(&runner, path, None)
            .unwrap()
            .view()
            .unwrap()
            .commits
            .is_empty()
    );
    fs::write(path.join("old [name].txt"), "original\n").unwrap();
    git(path, &["add", "."]);
    git(path, &["commit", "-m", "Initial"]);
    git(path, &["switch", "-c", "topic"]);
    git(path, &["mv", "old [name].txt", "new [name].txt"]);
    git(path, &["commit", "-m", "Rename a file"]);
    git(path, &["switch", "main"]);
    git(path, &["merge", "--no-ff", "topic", "-m", "Merge topic"]);
    let explorer = Explorer::open(&runner, path, None).unwrap();
    let view = explorer.view().unwrap();
    assert_eq!(view.commits.len(), 3);
    assert!(view.rows.len() > view.commits.len());
    assert_eq!(view.commits[0].parents.len(), 2);
    let rename = &view.commits[1].id;
    assert_eq!(
        explorer.detail(&runner, rename).unwrap().files[0]
            .old
            .as_deref(),
        Some("old [name].txt")
    );
    assert!(
        explorer
            .patch(&runner, rename, 0)
            .unwrap()
            .text
            .contains("rename to new [name].txt")
    );
    assert!(explorer.patch(&runner, rename, 99).is_err());
    assert!(explorer.detail(&runner, "HEAD").is_err());
    let topic = view
        .refs
        .iter()
        .position(|reference| reference.name == "topic")
        .unwrap();
    let scoped = explorer.rescope(&runner, Some(topic)).unwrap();
    assert_eq!(scoped.view().unwrap().commits.len(), 2);
    assert!(explorer.rescope(&runner, Some(100)).is_err());
    assert!(Explorer::open(&runner, &path.join("missing"), None).is_err());
}
