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
    git(&f.local, &["config", "--unset", "filter.sync-hook.clean"]);
    git(
        &f.local,
        &["config", "filter.sync-hook.smudge", "touch filter-ran; cat"],
    );
    let Err(err) = sync::pull_ff_only(&runner, &f.local) else {
        panic!("expected Git to refuse the repository-local smudge filter");
    };
    assert!(err.to_string().contains("worktree filters"), "{err}");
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

#[test]
fn pull_preserves_ignored_file_and_reports_successful_fetch() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    let original = git(&f.local, &["rev-parse", "HEAD"]);
    fs::write(f.local.join(".git/info/exclude"), "runtime.bin\n").unwrap();
    let local_bytes = b"locally generated\x00\xFF\n";
    fs::write(f.local.join("runtime.bin"), local_bytes).unwrap();
    commit(&f.other, "runtime.bin", "tracked upstream");
    git(&f.other, &["push", "origin", "main"]);

    let status = sync::status(&runner, &f.local).unwrap();
    assert!(!status.dirty, "the collision is invisible to normal status");
    let (receipt, refusal) = sync::pull_checked_report(&runner, &f.local, &status).unwrap();
    assert!(receipt.fetched_at() > 0);
    assert!(refusal.is_some());
    assert_eq!(git(&f.local, &["rev-parse", "HEAD"]), original);
    assert_eq!(fs::read(f.local.join("runtime.bin")).unwrap(), local_bytes);
    assert_eq!(
        git(&f.local, &["rev-parse", "refs/remotes/origin/main"]),
        git(&f.other, &["rev-parse", "HEAD"]),
    );
}

#[test]
fn repeated_fetch_keeps_disappearance_only_while_origin_ref_is_absent() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    git(&f.local, &["branch", "gone"]);
    git(&f.local, &["push", "-u", "origin", "gone"]);
    git(&f.other, &["push", "origin", "--delete", "gone"]);
    let first = sync::fetch_origin(&runner, &f.local).unwrap();
    let mut second = sync::fetch_origin(&runner, &f.local).unwrap();
    second.retain_gone_from(&first);
    assert_eq!(
        sync::cleanup_preview(&runner, &f.local, "main", &second)
            .unwrap()
            .len(),
        1
    );

    git(&f.other, &["push", "origin", "main:gone"]);
    let mut third = sync::fetch_origin(&runner, &f.local).unwrap();
    third.retain_gone_from(&second);
    assert!(
        sync::cleanup_preview(&runner, &f.local, "main", &third)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn cleanup_refuses_a_detached_linked_worktree() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    git(&f.local, &["branch", "gone"]);
    git(&f.local, &["push", "-u", "origin", "gone"]);
    git(&f.other, &["push", "origin", "--delete", "gone"]);
    let receipt = sync::fetch_origin(&runner, &f.local).unwrap();
    let preview = sync::cleanup_preview(&runner, &f.local, "main", &receipt).unwrap();
    assert_eq!(preview.len(), 1);
    let linked = f.root.path().join("detached");
    git(
        &f.local,
        &[
            "worktree",
            "add",
            "--detach",
            linked.to_str().unwrap(),
            "main",
        ],
    );
    let result = sync::cleanup_delete(
        &runner,
        &f.local,
        "main",
        &receipt,
        &[("gone".into(), preview[0].tip.clone())],
    );
    assert!(result.unwrap_err().to_string().contains("worktree"));
    assert!(!git(&f.local, &["branch", "--list", "gone"]).is_empty());
}

#[test]
fn pull_refuses_unsafe_merge_configuration_before_fetch() {
    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    let before = git(&f.local, &["rev-parse", "refs/remotes/origin/main"]);
    commit(&f.other, "remote", "remote");
    git(&f.other, &["push", "origin", "main"]);
    git(
        &f.local,
        &["config", "gpg.program", "./.git/custom-verification"],
    );
    let program = f.local.join(".git/custom-verification");
    fs::write(&program, "#!/bin/sh\ntouch ran-gpg\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    for (key, setting, explanation) in [
        ("merge.verifySignatures", "true", "signature verification"),
        (
            "merge.verifySignatures",
            "unknown",
            "signature verification",
        ),
        (
            "branch.main.mergeOptions",
            "--verify-signatures",
            "merge options",
        ),
    ] {
        git(&f.local, &["config", key, setting]);
        let err = sync::pull_ff_only(&runner, &f.local).err().unwrap();
        assert!(err.to_string().contains(explanation), "{err}");
        assert_eq!(
            git(&f.local, &["rev-parse", "refs/remotes/origin/main"]),
            before
        );
        assert!(!f.local.join("ran-gpg").exists());
        git(&f.local, &["config", "--unset", key]);
    }
}

#[test]
fn desktop_sync_refreshes_after_fetch_and_pull_but_rejects_stale_push() {
    use git_graph::desktop::{RepositoryView, SyncAction};

    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    let repo = RepositoryView::open(&runner, &f.local).unwrap();
    commit(&f.other, "incoming", "remote");
    git(&f.other, &["push", "origin", "main"]);

    let fetched = repo.synchronize(&runner, SyncAction::Fetch).unwrap();
    assert!(fetched.receipt.is_some());
    assert!(!f.local.join("incoming").exists());
    let reviewed = fetched.status.unwrap();
    assert_eq!(reviewed.summary().behind, Some(1));
    let pulled = repo
        .synchronize(&runner, SyncAction::Pull(&reviewed))
        .unwrap();
    assert!(pulled.refused.is_none());
    assert!(f.local.join("incoming").exists());

    commit(&f.local, "outgoing", "local");
    let reviewed = repo.sync_status(&runner).unwrap();
    let remote_before = git(&f.origin, &["rev-parse", "refs/heads/main"]);
    git(&f.local, &["checkout", "-b", "different"]);
    assert!(
        repo.synchronize(&runner, SyncAction::Push(&reviewed, None))
            .is_err()
    );
    assert_eq!(
        git(&f.origin, &["rev-parse", "refs/heads/main"]),
        remote_before
    );
    git(&f.local, &["checkout", "main"]);
    repo.synchronize(&runner, SyncAction::Push(&reviewed, None))
        .unwrap();
    assert_eq!(
        git(&f.origin, &["rev-parse", "refs/heads/main"]),
        git(&f.local, &["rev-parse", "HEAD"])
    );
}

#[test]
fn desktop_cleanup_rejects_entire_changed_selection_before_deleting() {
    use git_graph::desktop::{RepositoryView, SyncAction};

    let f = Fixture::new();
    let runner = GitRunner::resolve().unwrap();
    for name in ["gone-one", "gone-two"] {
        git(&f.local, &["branch", name]);
        git(&f.local, &["push", "-u", "origin", name]);
    }
    git(
        &f.other,
        &["push", "origin", "--delete", "gone-one", "gone-two"],
    );
    let repo = RepositoryView::open(&runner, &f.local).unwrap();
    let receipt = repo
        .synchronize(&runner, SyncAction::Fetch)
        .unwrap()
        .receipt
        .unwrap();
    let preview = repo.cleanup_preview(&runner, "main", &receipt).unwrap();
    assert_eq!(preview.branches().len(), 2);
    commit(&f.local, "later", "new merged tip");
    git(&f.local, &["branch", "-f", "gone-two", "main"]);
    assert!(repo.cleanup_apply(&runner, &preview, &[0, 1]).is_err());
    assert_eq!(
        git(&f.local, &["branch", "--list", "gone-one"]).trim(),
        "gone-one"
    );
    let preview = repo.cleanup_preview(&runner, "main", &receipt).unwrap();
    let applied = repo.cleanup_apply(&runner, &preview, &[0]).unwrap();
    assert!(applied.results[0].deleted);
    assert!(git(&f.local, &["branch", "--list", "gone-one"]).is_empty());
}
