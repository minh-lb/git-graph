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

#[test]
fn defaults_to_local_branches_and_can_show_cached_origin_without_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-b", "main"]);
    git(path, &["config", "user.name", "Demo"]);
    git(path, &["config", "user.email", "demo@example.invalid"]);
    git(path, &["commit", "--allow-empty", "-m", "Local"]);
    git(path, &["switch", "--detach"]);
    git(path, &["commit", "--allow-empty", "-m", "Origin only"]);
    git(path, &["update-ref", "refs/remotes/origin/feature", "HEAD"]);
    git(path, &["update-ref", "refs/remotes/other/feature", "HEAD"]);
    git(path, &["tag", "origin-timestamp"]);
    git(path, &["switch", "main"]);
    git(
        path,
        &["remote", "add", "origin", "https://unreachable.invalid/git"],
    );
    let runner = GitRunner::resolve().unwrap();
    let local = Explorer::open(&runner, path, None).unwrap();
    let view = local.view().unwrap();
    assert!(!view.include_origin);
    assert_eq!(view.commits.len(), 1);
    assert!(view.refs.iter().all(|reference| reference.kind != "remote"));
    let with_origin = local.set_origin(&runner, true).unwrap();
    let view = with_origin.view().unwrap();
    assert!(view.include_origin);
    assert_eq!(view.commits.len(), 2);
    assert!(
        !view
            .refs
            .iter()
            .any(|reference| reference.name == "other/feature")
    );
    let index = view
        .refs
        .iter()
        .position(|reference| reference.name == "origin/feature")
        .unwrap();
    let selected = with_origin.rescope(&runner, Some(index)).unwrap();
    assert!(selected.view().unwrap().include_origin);
    let local_again = selected.set_origin(&runner, false).unwrap();
    assert_eq!(local_again.scope_index(), None);
    assert_eq!(local_again.view().unwrap().commits.len(), 1);
}
