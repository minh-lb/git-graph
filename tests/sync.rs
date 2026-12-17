use git_graph::git::{process::GitRunner, sync};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
        .current_dir(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}
fn commit(path: &Path, file: &str, data: &str) {
    fs::write(path.join(file), data).unwrap();
    git(path, &["add", "--", file]);
    git(path, &["commit", "-m", data]);
}
struct Fixture {
    root: TempDir,
    origin: PathBuf,
    local: PathBuf,
    other: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let origin = root.path().join("origin.git");
        let local = root.path().join("local");
        let other = root.path().join("other");
        git(
            root.path(),
            &["init", "--bare", "-b", "main", origin.to_str().unwrap()],
        );
        git(
            root.path(),
            &["clone", origin.to_str().unwrap(), local.to_str().unwrap()],
        );
        commit(&local, "one", "one");
        git(&local, &["push", "-u", "origin", "main"]);
        git(
            root.path(),
            &["clone", origin.to_str().unwrap(), other.to_str().unwrap()],
        );
        Self {
            root,
            origin,
            local,
            other,
        }
    }
}
#[test]
fn fetch_reports_ahead_behind_without_editing_worktree_and_pull_only_ff() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    let original = git(&f.local, &["rev-parse", "HEAD"]);
    commit(&f.other, "other", "remote");
    git(&f.other, &["push", "origin", "main"]);
    fs::write(f.local.join("one"), "dirty").unwrap();
    let receipt = sync::fetch_origin(&runner, &f.local).unwrap();
    assert!(receipt.fetched_at() > 0);
    assert_eq!(git(&f.local, &["rev-parse", "HEAD"]), original);
    assert_eq!(fs::read_to_string(f.local.join("one")).unwrap(), "dirty");
    let status = sync::status(&runner, &f.local).unwrap();
    assert_eq!(status.upstream.as_deref(), Some("origin/main"));
    assert_eq!(
        (status.ahead, status.behind, status.dirty),
        (Some(0), Some(1), true)
    );
    assert!(sync::pull_ff_only(&runner, &f.local).is_err());
    fs::write(f.local.join("one"), "one").unwrap();
    sync::pull_ff_only(&runner, &f.local).unwrap();
    assert_eq!(fs::read_to_string(f.local.join("other")).unwrap(), "remote");

    commit(&f.local, "local", "local-only");
    commit(&f.other, "other2", "remote-only");
    git(&f.other, &["push", "origin", "main"]);
    let local = git(&f.local, &["rev-parse", "HEAD"]);
    assert!(
        sync::pull_ff_only(&runner, &f.local)
            .err()
            .unwrap()
            .to_string()
            .contains("diverged")
    );
    assert_eq!(git(&f.local, &["rev-parse", "HEAD"]), local);
    assert_eq!(
        fs::read_to_string(f.local.join("local")).unwrap(),
        "local-only"
    );
    assert!(!f.local.join("other2").exists());
    assert!(sync::push(&runner, &f.local, None).is_err());
}
#[test]
fn push_requires_explicit_absent_destination_for_new_upstream() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    git(&f.local, &["switch", "-c", "topic"]);
    commit(&f.local, "topic", "topic");
    assert!(sync::push(&runner, &f.local, None).is_err());
    assert!(sync::push(&runner, &f.local, Some("main")).is_err());
    sync::push(&runner, &f.local, Some("topic")).unwrap();
    let current = git(&f.local, &["rev-parse", "HEAD"]);
    assert_eq!(git(&f.origin, &["rev-parse", "refs/heads/topic"]), current);
    assert_eq!(
        sync::status(&runner, &f.local).unwrap().upstream.as_deref(),
        Some("origin/topic")
    );
    commit(&f.local, "topic", "another");
    sync::push(&runner, &f.local, None).unwrap();
    assert_ne!(git(&f.origin, &["rev-parse", "refs/heads/topic"]), current);
}
#[test]
fn cleanup_only_previously_tracked_merged_and_not_checked_out() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    for name in ["eligible", "occupied", "unmerged", "changed"] {
        git(&f.local, &["branch", name]);
        git(&f.local, &["push", "-u", "origin", name]);
    }
    git(&f.local, &["switch", "unmerged"]);
    commit(&f.local, "unfinished", "pristine");
    git(&f.local, &["switch", "main"]);
    git(&f.local, &["branch", "never"]);
    git(&f.local, &["config", "branch.never.remote", "origin"]);
    git(
        &f.local,
        &["config", "branch.never.merge", "refs/heads/never"],
    );
    let occupied = f.root.path().join("occupied");
    git(
        &f.local,
        &["worktree", "add", occupied.to_str().unwrap(), "occupied"],
    );
    git(
        &f.other,
        &[
            "push", "origin", "--delete", "eligible", "occupied", "unmerged", "changed",
        ],
    );
    let receipt = sync::fetch_origin(&runner, &f.local).unwrap();
    let candidates = sync::cleanup_preview(&runner, &f.local, "main", &receipt).unwrap();
    assert_eq!(
        candidates
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        vec!["changed", "eligible"]
    );
    git(&f.local, &["switch", "changed"]);
    commit(&f.local, "new", "unmerged now");
    git(&f.local, &["switch", "main"]);
    git(&f.local, &["branch", "alternative"]);
    git(&f.local, &["switch", "alternative"]);
    commit(&f.local, "merged", "different merged tip");
    git(&f.local, &["switch", "main"]);
    git(&f.local, &["merge", "--ff-only", "alternative"]);
    git(&f.local, &["branch", "-f", "changed", "main"]);
    let old = |name: &str| {
        candidates
            .iter()
            .find(|b| b.name == name)
            .unwrap()
            .tip
            .clone()
    };
    let out = sync::cleanup_delete(
        &runner,
        &f.local,
        "main",
        &receipt,
        &[
            ("eligible".into(), old("eligible")),
            ("changed".into(), old("changed")),
            ("never".into(), old("eligible")),
        ],
    )
    .unwrap();
    assert!(out[0].deleted, "{:?}", out[0]);
    assert!(!out[1].deleted);
    assert!(!out[2].deleted);
    assert!(git(&f.local, &["branch", "--list", "eligible"]).is_empty());
    assert!(!git(&f.local, &["branch", "--list", "occupied"]).is_empty());
    assert!(sync::cleanup_preview(&runner, &f.other, "main", &receipt).is_err());
}

#[test]
fn sync_refuses_effective_executable_hooks_without_running_them() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    commit(&f.other, "remote", "remote");
    git(&f.other, &["push", "origin", "main"]);
    let remote = git(&f.origin, &["rev-parse", "main"]);
    let local = git(&f.local, &["rev-parse", "HEAD"]);
    fs::create_dir(f.local.join("own-hooks")).unwrap();
    git(&f.local, &["config", "core.hooksPath", "own-hooks"]);
    for (hook, location) in [("post-merge", "own-hooks"), ("pre-push", ".git/hooks")] {
        let script = f.local.join(location).join(hook);
        fs::write(&script, "#!/bin/sh\ntouch hooked\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let err = sync::pull_ff_only(&runner, &f.local).err().unwrap();
    assert!(err.to_string().contains("post-merge"), "{err}");
    assert_eq!(git(&f.local, &["rev-parse", "HEAD"]), local);
    git(&f.local, &["config", "--unset", "core.hooksPath"]);
    let err = sync::push(&runner, &f.local, None).unwrap_err();
    assert!(err.to_string().contains("pre-push"), "{err}");
    assert_eq!(git(&f.origin, &["rev-parse", "main"]), remote);
    assert!(!f.local.join("hooked").exists());
}

#[test]
fn sync_refuses_to_run_repository_filters_while_reading_status() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    commit(&f.local, ".gitattributes", "one filter=sync-hook");
    fs::write(f.local.join("one"), "different").unwrap();
    git(
        &f.local,
        &["config", "filter.sync-hook.clean", "touch filter-ran; cat"],
    );
    let err = sync::status(&runner, &f.local).unwrap_err();
    assert!(err.to_string().contains("worktree filters"), "{err}");
    assert!(sync::pull_ff_only(&runner, &f.local).is_err());
    assert!(!f.local.join("filter-ran").exists());
}

#[test]
fn checked_sync_refuses_to_target_a_different_branch_after_confirmation() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    let approved = sync::status(&runner, &f.local).unwrap();
    let head = git(&f.local, &["rev-parse", "HEAD"]);
    assert_eq!(approved.tip.as_deref(), Some(head.as_str()));
    git(
        &f.local,
        &["switch", "-c", "different", "--track", "origin/main"],
    );
    let err = sync::push_checked(&runner, &f.local, None, &approved).unwrap_err();
    assert!(err.to_string().contains("branch, tip, or upstream changed"));
    let err = sync::pull_checked(&runner, &f.local, &approved)
        .err()
        .unwrap();
    assert!(err.to_string().contains("branch, tip, or upstream changed"));
}

#[test]
fn sync_refuses_reference_transaction_hook_and_preserves_cleanup_receipts() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    git(&f.local, &["branch", "eligible"]);
    git(&f.local, &["push", "-u", "origin", "eligible"]);
    git(&f.other, &["push", "origin", "--delete", "eligible"]);
    let receipt = sync::fetch_origin(&runner, &f.local).unwrap();
    let candidates = sync::cleanup_preview(&runner, &f.local, "main", &receipt).unwrap();
    let selected = [
        ("eligible".into(), candidates[0].tip.clone()),
        ("-invalid".into(), candidates[0].tip.clone()),
    ];

    let hook = f.local.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\ntouch ran-ref-hook\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let hook_error = |err: git_graph::error::Error| {
        assert!(err.to_string().contains("reference-transaction"), "{err}");
    };
    hook_error(sync::fetch_origin(&runner, &f.local).err().unwrap());
    hook_error(sync::push(&runner, &f.local, None).unwrap_err());
    hook_error(sync::cleanup_delete(&runner, &f.local, "main", &receipt, &selected).unwrap_err());
    assert!(!git(&f.local, &["branch", "--list", "eligible"]).is_empty());
    assert!(!f.local.join("ran-ref-hook").exists());

    fs::remove_file(hook).unwrap();
    let result = sync::cleanup_delete(&runner, &f.local, "main", &receipt, &selected).unwrap();
    assert!(result[0].deleted, "{:?}", result[0]);
    assert!(!result[1].deleted);
    assert!(result[1].error.is_some());
}
