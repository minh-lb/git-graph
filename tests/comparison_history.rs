use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use git_graph::{domain::Scope, error::Error, explorer::Explorer, git::process::GitRunner};

fn git(path: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim_end().into()
}

fn repo(path: &Path) {
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["config", "user.name", "Fixture"]);
    git(path, &["config", "user.email", "fixture@example.invalid"]);
    fs::write(path.join("seed.txt"), "seed\n").unwrap();
    git(path, &["add", "--", "seed.txt"]);
    git(path, &["commit", "-qm", "Common seed"]);
}

fn branch(explorer: &Explorer, name: &str) -> usize {
    explorer
        .view()
        .unwrap()
        .refs
        .iter()
        .position(|reference| reference.name == name)
        .unwrap()
}

#[test]
fn compares_loaded_tips_even_when_origin_moves_and_head_is_detached() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    repo(path);
    let fork = git(path, &["rev-parse", "HEAD"]);
    git(path, &["switch", "-qc", "feature"]);
    fs::write(path.join("feature.txt"), "original comparison\n").unwrap();
    git(path, &["add", "--", "feature.txt"]);
    git(path, &["commit", "-qm", "Feature commit"]);
    let origin = git(path, &["rev-parse", "HEAD"]);
    git(
        path,
        &["update-ref", "refs/remotes/origin/feature", &origin],
    );
    git(path, &["switch", "-q", "main"]);
    git(path, &["commit", "-qm", "Main commit", "--allow-empty"]);
    let base = git(path, &["rev-parse", "HEAD"]);
    git(path, &["switch", "--detach", "-q"]);
    let runner = GitRunner::resolve().unwrap();
    let explorer = Explorer::open(
        &runner,
        path,
        Some(Scope::Branches {
            include_origin: true,
        }),
    )
    .unwrap();

    // Comparison uses the snapshot's exact tips, never a freshly resolved ref name.
    git(path, &["update-ref", "refs/remotes/origin/feature", &base]);
    let comparison = explorer
        .compare(
            &runner,
            branch(&explorer, "main"),
            branch(&explorer, "origin/feature"),
        )
        .unwrap();
    assert_eq!(comparison.merge_base, fork);
    assert_eq!(comparison.base, base);
    assert_eq!(comparison.compare, origin);
    assert_eq!(comparison.base_only.len(), 1);
    assert_eq!(comparison.base_only[0].subject, "Main commit");
    assert_eq!(comparison.compare_only.len(), 1);
    assert_eq!(comparison.compare_only[0].subject, "Feature commit");
    assert_eq!(comparison.files.len(), 1);
    assert_eq!(comparison.files[0].path, "feature.txt");
    let patch = explorer.compare_patch(&runner, &comparison, 0).unwrap();
    assert!(patch.text.contains("+original comparison"));
    assert!(explorer.compare_patch(&runner, &comparison, 1).is_err());
    assert!(
        explorer
            .compare(&runner, usize::MAX, branch(&explorer, "main"))
            .is_err()
    );
    let same = explorer
        .compare(
            &runner,
            branch(&explorer, "main"),
            branch(&explorer, "main"),
        )
        .unwrap();
    assert!(same.base_only.is_empty() && same.compare_only.is_empty() && same.files.is_empty());
}

#[test]
fn unrelated_histories_report_no_merge_base() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    repo(path);
    git(path, &["switch", "--orphan", "other"]);
    git(path, &["commit", "--allow-empty", "-qm", "Other root"]);
    let runner = GitRunner::resolve().unwrap();
    let explorer = Explorer::open(&runner, path, None).unwrap();
    assert!(matches!(
        explorer.compare(
            &runner,
            branch(&explorer, "main"),
            branch(&explorer, "other")
        ),
        Err(Error::NoMergeBase)
    ));
}

fn append_many(path: &Path, count: usize) {
    let mut process = Command::new("git")
        .current_dir(path)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let previous = git(path, &["rev-parse", "HEAD"]);
    for index in 0..count {
        writeln!(
            input,
            "commit refs/heads/main\ncommitter Fixture <fixture@example.invalid> {} +0000\ndata 1\nX",
            1_700_000_000 + index
        )
        .unwrap();
        if index == 0 {
            writeln!(input, "from {previous}").unwrap();
        }
    }
    drop(input);
    assert!(process.wait().unwrap().success());
}

#[test]
fn expands_original_history_and_keeps_the_same_parent_links() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    repo(path);
    git(path, &["branch", "base"]);
    append_many(path, 525);
    let runner = GitRunner::resolve().unwrap();
    let explorer = Explorer::open(&runner, path, None).unwrap();
    let before = explorer.view().unwrap();
    assert_eq!(before.commits.len(), 500);
    assert!(before.can_load_older);
    let expanded = explorer.load_older(&runner).unwrap().view().unwrap();
    assert_eq!(expanded.commits.len(), 526);
    assert!(!expanded.can_load_older);
    assert_eq!(expanded.history_limit, 1000);
    for (old, new) in before.commits.iter().zip(&expanded.commits) {
        assert_eq!(old.id, new.id);
        assert_eq!(old.parents, new.parents);
    }
    assert_eq!(expanded.commits[499].parents[0], expanded.commits[500].id);

    let comparison = explorer
        .compare(
            &runner,
            branch(&explorer, "base"),
            branch(&explorer, "main"),
        )
        .unwrap();
    assert!(comparison.base_only.is_empty());
    assert_eq!(comparison.compare_only.len(), 200);
    assert!(comparison.compare_truncated);

    git(path, &["branch", "changed"]);
    assert!(matches!(
        explorer.load_older(&runner),
        Err(Error::HistoryChanged)
    ));
}
