use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

use git_graph::git::{
    branches::{BranchAction, BranchTarget, apply},
    process::GitRunner,
};

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn exists(path: &Path, reference: &str) -> bool {
    Command::new("git")
        .current_dir(path)
        .args(["show-ref", "--verify", "--quiet", reference])
        .status()
        .unwrap()
        .success()
}

fn fixture(path: &Path) -> String {
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.invalid"]);
    fs::write(path.join("hello"), "original\n").unwrap();
    git(path, &["add", "hello"]);
    git(path, &["commit", "-m", "Initial"]);
    git(path, &["rev-parse", "HEAD"])
}

#[test]
fn local_mutations_preserve_checkout_and_reject_unsafe_or_unmerged_deletion() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    let main = fixture(path);
    let hook = path.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\n: > hook-ran\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let runner = GitRunner::resolve().unwrap();
    let edit = |action, name, new, commit| {
        apply(
            &runner,
            path,
            BranchTarget::Local,
            action,
            name,
            new,
            commit,
        )
    };
    fs::write(path.join("hello"), "working tree change\n").unwrap();
    edit(BranchAction::Create, "topic/demo", None, Some(&main)).unwrap();
    assert_eq!(git(path, &["rev-parse", "topic/demo"]), main);
    assert!(edit(BranchAction::Create, "main", None, Some(&main)).is_err());
    for bad in ["-bad", "refs/heads/a", "HEAD", "..", "a:b", "@{-1}", "x\ny"] {
        assert!(
            edit(BranchAction::Create, bad, None, Some(&main)).is_err(),
            "{bad}"
        );
    }
    assert!(edit(BranchAction::Create, "not-from-a-name", None, Some("HEAD")).is_err());
    edit(
        BranchAction::Rename,
        "topic/demo",
        Some("topic/renamed"),
        None,
    )
    .unwrap();
    assert!(!exists(path, "refs/heads/topic/demo"));
    assert_eq!(git(path, &["rev-parse", "topic/renamed"]), main);
    assert!(edit(BranchAction::Delete, "main", None, None).is_err());
    edit(BranchAction::Delete, "topic/renamed", None, None).unwrap();
    assert!(!exists(path, "refs/heads/topic/renamed"));
    assert_eq!(git(path, &["branch", "--show-current"]), "main");
    assert!(!path.join("hook-ran").exists());
    assert_eq!(
        fs::read_to_string(path.join("hello")).unwrap(),
        "working tree change\n"
    );

    git(path, &["switch", "-c", "unmerged"]);
    git(path, &["commit", "-am", "Unmerged change"]);
    git(path, &["switch", "main"]);
    assert!(edit(BranchAction::Delete, "unmerged", None, None).is_err());
    assert!(exists(path, "refs/heads/unmerged"));
}

#[test]
fn origin_mutations_are_atomic_guarded_and_do_not_check_out() {
    let local = tempfile::tempdir().unwrap();
    let origin = tempfile::tempdir().unwrap();
    let path = local.path();
    let bare = origin.path();
    let main = fixture(path);
    git(bare, &["init", "--bare", "-b", "main"]);
    git(path, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(path, &["push", "origin", "main"]);
    let receive_hook = bare.join("hooks/pre-receive");
    fs::write(&receive_hook, "#!/bin/sh\n: > origin-hook-ran\n").unwrap();
    fs::set_permissions(&receive_hook, fs::Permissions::from_mode(0o700)).unwrap();

    let runner = GitRunner::resolve().unwrap();
    let edit = |action, name, new, commit| {
        apply(
            &runner,
            path,
            BranchTarget::Origin,
            action,
            name,
            new,
            commit,
        )
    };
    fs::write(path.join("hello"), "untouched\n").unwrap();
    edit(BranchAction::Create, "demo", None, Some(&main)).unwrap();
    assert_eq!(git(bare, &["rev-parse", "refs/heads/demo"]), main);
    assert_eq!(git(path, &["rev-parse", "refs/remotes/origin/demo"]), main);
    assert!(edit(BranchAction::Create, "demo", None, Some(&main)).is_err());
    assert!(edit(BranchAction::Rename, "demo", Some("main"), None).is_err());

    git(bare, &["config", "receive.advertiseAtomic", "false"]);
    assert!(edit(BranchAction::Rename, "demo", Some("other"), None).is_err());
    assert!(exists(bare, "refs/heads/demo"));
    assert!(!exists(bare, "refs/heads/other"));
    git(bare, &["config", "receive.advertiseAtomic", "true"]);

    edit(BranchAction::Rename, "demo", Some("other"), None).unwrap();
    assert!(!exists(bare, "refs/heads/demo"));
    assert!(!exists(path, "refs/remotes/origin/demo"));
    assert_eq!(git(bare, &["rev-parse", "refs/heads/other"]), main);
    assert_eq!(git(path, &["rev-parse", "refs/remotes/origin/other"]), main);
    edit(BranchAction::Delete, "other", None, None).unwrap();
    assert!(!exists(bare, "refs/heads/other"));
    assert!(!exists(path, "refs/remotes/origin/other"));

    // Cached origin refs may have changed since the remote was observed.
    // Never replace or delete a locally newer or different cache entry.
    let tree = git(path, &["rev-parse", "HEAD^{tree}"]);
    let cached = git(
        path,
        &[
            "commit-tree",
            &tree,
            "-p",
            "HEAD",
            "-m",
            "Different cached tip",
        ],
    );
    git(
        path,
        &["update-ref", "refs/remotes/origin/cache-race", &cached],
    );
    edit(BranchAction::Create, "cache-race", None, Some(&main)).unwrap();
    assert_eq!(git(bare, &["rev-parse", "refs/heads/cache-race"]), main);
    assert_eq!(
        git(path, &["rev-parse", "refs/remotes/origin/cache-race"]),
        cached
    );
    edit(BranchAction::Delete, "cache-race", None, None).unwrap();
    assert!(!exists(bare, "refs/heads/cache-race"));
    assert_eq!(
        git(path, &["rev-parse", "refs/remotes/origin/cache-race"]),
        cached
    );

    assert!(edit(BranchAction::Delete, "main", None, None).is_err());
    assert!(exists(bare, "refs/heads/main"));
    assert!(!bare.join("origin-hook-ran").exists());
    assert_eq!(git(path, &["branch", "--show-current"]), "main");
    assert_eq!(
        fs::read_to_string(path.join("hello")).unwrap(),
        "untouched\n"
    );
}

#[test]
fn rename_fetches_an_uncached_tip_only_into_the_temporary_repository() {
    let local = tempfile::tempdir().unwrap();
    let origin = tempfile::tempdir().unwrap();
    let writer = tempfile::tempdir().unwrap();
    let path = local.path();
    let bare = origin.path();
    fixture(path);
    let unseen = fixture(writer.path());
    git(
        writer.path(),
        &[
            "commit",
            "--allow-empty",
            "-m",
            "Not in the first repository",
        ],
    );
    let tip = git(writer.path(), &["rev-parse", "HEAD"]);
    assert_ne!(tip, unseen);
    git(bare, &["init", "--bare", "-b", "main"]);
    git(
        writer.path(),
        &["push", bare.to_str().unwrap(), "HEAD:refs/heads/uncached"],
    );
    git(path, &["remote", "add", "origin", bare.to_str().unwrap()]);

    let runner = GitRunner::resolve().unwrap();
    apply(
        &runner,
        path,
        BranchTarget::Origin,
        BranchAction::Rename,
        "uncached",
        Some("renamed"),
        None,
    )
    .unwrap();
    assert_eq!(git(bare, &["rev-parse", "refs/heads/renamed"]), tip);
    assert!(!exists(bare, "refs/heads/uncached"));
    assert!(!path.join(".git/FETCH_HEAD").exists());
}

#[test]
fn origin_rejects_executable_transport_and_multiple_destinations() {
    let local = tempfile::tempdir().unwrap();
    let path = local.path();
    let commit = fixture(path);
    let runner = GitRunner::resolve().unwrap();
    git(path, &["remote", "add", "origin", "ext::malicious"]);
    let act = || {
        apply(
            &runner,
            path,
            BranchTarget::Origin,
            BranchAction::Create,
            "demo",
            None,
            Some(&commit),
        )
    };
    assert!(act().unwrap_err().to_string().contains("direct SSH"));
    git(
        path,
        &["config", "--add", "remote.origin.pushurl", "/dev/null"],
    );
    git(path, &["config", "--add", "remote.origin.pushurl", "/tmp"]);
    assert!(
        act()
            .unwrap_err()
            .to_string()
            .contains("exactly one push destination")
    );
}

#[test]
fn desktop_branch_actions_use_loaded_commit_and_require_explicit_confirmation() {
    use git_graph::desktop::{BranchEdit, RepositoryView};
    let local = tempfile::tempdir().unwrap();
    let origin = tempfile::tempdir().unwrap();
    let path = local.path();
    let bare = origin.path();
    let id = fixture(path);
    git(bare, &["init", "--bare", "-b", "main"]);
    git(path, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(path, &["push", "origin", "main"]);
    let runner = GitRunner::resolve().unwrap();
    let repo = RepositoryView::open(&runner, path).unwrap();
    assert!(
        repo.edit_branch(
            &runner,
            BranchEdit::Create {
                target: BranchTarget::Origin,
                name: "forbidden",
                commit: "HEAD"
            }
        )
        .is_err()
    );
    assert!(!exists(bare, "refs/heads/forbidden"));
    let repo = repo
        .edit_branch(
            &runner,
            BranchEdit::Create {
                target: BranchTarget::Origin,
                name: "reviewed",
                commit: &id,
            },
        )
        .unwrap()
        .unwrap()
        .origin(&runner, true)
        .unwrap();
    let index = repo
        .view
        .refs
        .iter()
        .position(|reference| reference.name == "origin/reviewed")
        .unwrap();
    assert!(
        repo.edit_branch(
            &runner,
            BranchEdit::Rename {
                index,
                name: "renamed",
                confirmed: false
            }
        )
        .is_err()
    );
    assert!(exists(bare, "refs/heads/reviewed"));
    fs::write(path.join("other"), "new commit").unwrap();
    git(path, &["add", "other"]);
    git(path, &["commit", "-m", "A different tip"]);
    git(path, &["push", "origin", "main:reviewed"]);
    assert!(
        repo.edit_branch(
            &runner,
            BranchEdit::Delete {
                index,
                confirmed: true
            }
        )
        .is_err()
    );
    assert!(exists(bare, "refs/heads/reviewed"));
    let refreshed = repo
        .synchronize(&runner, git_graph::desktop::SyncAction::Fetch)
        .unwrap()
        .history
        .unwrap();
    let index = refreshed
        .view
        .refs
        .iter()
        .position(|reference| reference.name == "origin/reviewed")
        .unwrap();
    let renamed = refreshed
        .edit_branch(
            &runner,
            BranchEdit::Rename {
                index,
                name: "renamed",
                confirmed: true,
            },
        )
        .unwrap()
        .unwrap();
    assert!(!exists(bare, "refs/heads/reviewed"));
    let index = renamed
        .view
        .refs
        .iter()
        .position(|reference| reference.name == "origin/renamed")
        .unwrap();
    renamed
        .edit_branch(
            &runner,
            BranchEdit::Delete {
                index,
                confirmed: true,
            },
        )
        .unwrap()
        .unwrap();
    assert!(!exists(bare, "refs/heads/renamed"));
    assert_eq!(git(path, &["branch", "--show-current"]), "main");
}

#[test]
fn gpui_keeps_local_creation_but_refuses_manual_local_rename_and_delete() {
    use git_graph::desktop::{BranchEdit, RepositoryView};

    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path();
    let id = fixture(path);
    let runner = GitRunner::resolve().unwrap();
    let repo = RepositoryView::open(&runner, path)
        .unwrap()
        .edit_branch(
            &runner,
            BranchEdit::Create {
                target: BranchTarget::Local,
                name: "keep-local",
                commit: &id,
            },
        )
        .unwrap()
        .unwrap();
    let index = repo
        .view
        .refs
        .iter()
        .position(|branch| branch.name == "keep-local")
        .unwrap();
    let rename = repo.edit_branch(
        &runner,
        BranchEdit::Rename {
            index,
            name: "must-not-exist",
            confirmed: true,
        },
    );
    assert!(rename.is_err());
    let deletion = repo.edit_branch(
        &runner,
        BranchEdit::Delete {
            index,
            confirmed: true,
        },
    );
    assert!(deletion.is_err());
    assert!(!exists(path, "refs/heads/must-not-exist"));
    assert_eq!(git(path, &["rev-parse", "refs/heads/keep-local"]), id);
    assert_eq!(git(path, &["branch", "--show-current"]), "main");
}
