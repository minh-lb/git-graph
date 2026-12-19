use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

use git_graph::git::{
    process::GitRunner,
    working::{Side, WorkingDiff, WorkingTree, read},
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
    String::from_utf8(out.stdout).unwrap().trim_end().into()
}

fn fixture(path: &Path) -> GitRunner {
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.invalid"]);
    GitRunner::resolve().unwrap()
}

fn id(tree: &WorkingTree, side: Side, path: &str) -> usize {
    tree.view()
        .entries
        .iter()
        .find(|e| e.side == side && e.path == path)
        .unwrap()
        .id
}

fn line(diff: &WorkingDiff, text: &str) -> usize {
    diff.text.lines().position(|l| l == text).unwrap()
}

#[test]
fn mixed_changes_stage_and_unstage_only_selected_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    fs::write(path.join("file"), "anchor\nold\nlast\n").unwrap();
    git(path, &["add", "file"]);
    git(path, &["commit", "-m", "Initial"]);
    fs::write(path.join("file"), "anchor\nstaged\nlast\n").unwrap();
    git(path, &["add", "file"]);
    fs::write(
        path.join("file"),
        "anchor\nstaged\nextra one\nextra two\nlast\n",
    )
    .unwrap();
    fs::write(path.join("unrelated"), "untouched\n").unwrap();
    let tree = read(&runner, path).unwrap();
    assert!(tree.view().can_commit);
    id(&tree, Side::Staged, "file");
    id(&tree, Side::Untracked, "unrelated");
    let unstaged = id(&tree, Side::Unstaged, "file");
    let diff = tree.diff(&runner, unstaged).unwrap();
    assert!(diff.partial);
    tree.stage(
        &runner,
        unstaged,
        &diff.version,
        Some(&[line(&diff, "+extra two")]),
    )
    .unwrap();
    assert_eq!(
        git(path, &["show", ":file"]),
        "anchor\nstaged\nextra two\nlast"
    );
    assert_eq!(git(path, &["diff", "--cached", "--name-only"]), "file");
    let tree = read(&runner, path).unwrap();
    let staged = id(&tree, Side::Staged, "file");
    let diff = tree.diff(&runner, staged).unwrap();
    tree.unstage(
        &runner,
        staged,
        &diff.version,
        Some(&[line(&diff, "+extra two")]),
    )
    .unwrap();
    assert_eq!(git(path, &["show", ":file"]), "anchor\nstaged\nlast");
    assert_eq!(
        fs::read_to_string(path.join("file")).unwrap(),
        "anchor\nstaged\nextra one\nextra two\nlast\n"
    );
}

#[test]
fn full_file_mutations_handle_unborn_paths_and_reject_stale_previews() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    let name = ":(glob)* - file.bin";
    fs::write(path.join(name), b"abc\0def").unwrap();
    fs::write(path.join("other"), "never staged\n").unwrap();
    let tree = read(&runner, path).unwrap();
    let n = id(&tree, Side::Untracked, name);
    let diff = tree.diff(&runner, n).unwrap();
    assert!(diff.binary);
    assert!(!diff.partial);
    assert!(tree.stage(&runner, n, &diff.version, Some(&[0])).is_err());
    fs::write(path.join(name), b"def\0abc").unwrap();
    assert!(tree.stage(&runner, n, &diff.version, None).is_err());
    let diff = tree.diff(&runner, n).unwrap();
    tree.stage(&runner, n, &diff.version, None).unwrap();
    assert_eq!(git(path, &["diff", "--cached", "--name-only"]), name);
    let tree = read(&runner, path).unwrap();
    let n = id(&tree, Side::Staged, name);
    let diff = tree.diff(&runner, n).unwrap();
    tree.unstage(&runner, n, &diff.version, None).unwrap();
    assert!(git(path, &["ls-files"]).is_empty());
}

#[test]
fn commit_keeps_hooks_and_only_commits_the_reviewed_index() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    fs::write(path.join("staged"), "first\n").unwrap();
    fs::write(path.join("other"), "not staged\n").unwrap();
    git(path, &["add", "staged"]);
    fs::write(path.join("staged"), "not in commit\n").unwrap();
    let hook_folder = path.join("custom-hooks");
    fs::create_dir(&hook_folder).unwrap();
    git(path, &["config", "core.hooksPath", "custom-hooks"]);
    let hook = hook_folder.join("pre-commit");
    fs::write(&hook, "#!/bin/sh\necho 'no from hook' >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let tree = read(&runner, path).unwrap();
    let err = tree.commit(&runner, "Commit only first").unwrap_err();
    assert!(err.to_string().contains("no from hook"), "{err}");
    assert_eq!(git(path, &["ls-files"]), "staged");
    fs::write(&hook, "#!/bin/sh\ngit add -- other\n").unwrap();
    assert!(tree.commit(&runner, "Commit only first").is_err());
    assert_eq!(git(path, &["ls-files"]), "staged");
    assert_eq!(git(path, &["rev-list", "--all", "--count"]), "0");
    fs::write(&hook, "#!/bin/sh\n: > hook-ran\n").unwrap();
    let commit = tree.commit(&runner, "Commit only first\n\nBody.").unwrap();
    assert_eq!(git(path, &["rev-parse", "HEAD"]), commit);
    assert_eq!(
        git(path, &["log", "-1", "--format=%B"]),
        "Commit only first\n\nBody."
    );
    assert_eq!(git(path, &["ls-tree", "--name-only", "HEAD"]), "staged");
    assert_eq!(git(path, &["show", "HEAD:staged"]), "first");
    assert_eq!(
        fs::read_to_string(path.join("staged")).unwrap(),
        "not in commit\n"
    );
    assert!(path.join("hook-ran").exists());
}

#[test]
fn deleted_and_raw_name_paths_stage_exactly_and_respect_an_external_index_lock() {
    use std::os::unix::ffi::OsStrExt;

    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    fs::write(path.join("deleted"), "one\ntwo\n").unwrap();
    git(path, &["add", "deleted"]);
    git(path, &["commit", "-m", "Initial"]);
    fs::remove_file(path.join("deleted")).unwrap();
    // APFS accepts newlines and Unicode in names but rejects invalid UTF-8.
    #[cfg(target_os = "macos")]
    let odd = std::ffi::OsStr::new("--odd-🧪\nfile");
    #[cfg(not(target_os = "macos"))]
    let odd = std::ffi::OsStr::from_bytes(b"--odd-\xff\nfile");
    fs::write(path.join(odd), "only this file\n").unwrap();
    let tree = read(&runner, path).unwrap();
    let change = tree
        .view()
        .entries
        .iter()
        .find(|e| e.side == Side::Untracked)
        .unwrap();
    let diff = tree.diff(&runner, change.id).unwrap();
    let lock = path.join(".git/index.lock");
    fs::write(&lock, "external lock").unwrap();
    assert!(tree.stage(&runner, change.id, &diff.version, None).is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "external lock");
    fs::remove_file(lock).unwrap();
    tree.stage(&runner, change.id, &diff.version, None).unwrap();
    let out = Command::new("git")
        .current_dir(path)
        .args(["diff", "--cached", "--name-only", "-z"])
        .output()
        .unwrap();
    assert_eq!(out.stdout, [odd.as_bytes(), &[0]].concat());
    let tree = read(&runner, path).unwrap();
    let n = id(&tree, Side::Unstaged, "deleted");
    let diff = tree.diff(&runner, n).unwrap();
    assert!(!diff.partial);
    tree.stage(&runner, n, &diff.version, None).unwrap();
    let tree = read(&runner, path).unwrap();
    let n = id(&tree, Side::Staged, "deleted");
    let diff = tree.diff(&runner, n).unwrap();
    tree.unstage(&runner, n, &diff.version, None).unwrap();
    assert!(!path.join("deleted").exists());
    assert_eq!(git(path, &["show", ":deleted"]), "one\ntwo");
}

#[test]
fn linked_worktree_and_split_index_are_preserved_or_safely_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("main");
    fs::create_dir(&path).unwrap();
    let runner = fixture(&path);
    fs::write(path.join("file"), "one\ntwo\n").unwrap();
    git(&path, &["add", "file"]);
    git(&path, &["commit", "-m", "Initial"]);
    let original = git(&path, &["rev-parse", "HEAD"]);
    let linked = tmp.path().join("linked");
    git(
        &path,
        &["worktree", "add", "-b", "topic", linked.to_str().unwrap()],
    );
    git(&linked, &["update-index", "--split-index"]);
    fs::write(linked.join("file"), "one\nnew\ntwo\n").unwrap();
    let tree = read(&runner, &linked).unwrap();
    let n = id(&tree, Side::Unstaged, "file");
    let diff = tree.diff(&runner, n).unwrap();
    tree.stage(&runner, n, &diff.version, Some(&[line(&diff, "+new")]))
        .unwrap();
    let tree = read(&runner, &linked).unwrap();
    tree.commit(&runner, "Linked commit").unwrap();
    assert_eq!(git(&linked, &["show", "HEAD:file"]), "one\nnew\ntwo");
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), original);
}

#[test]
fn conflict_is_visible_without_staging_or_creating_a_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    fs::write(path.join("conflict"), "base\n").unwrap();
    git(path, &["add", "conflict"]);
    git(path, &["commit", "-m", "Initial"]);
    git(path, &["checkout", "-b", "other"]);
    fs::write(path.join("conflict"), "other\n").unwrap();
    git(path, &["commit", "-am", "Other"]);
    git(path, &["checkout", "main"]);
    fs::write(path.join("conflict"), "main\n").unwrap();
    git(path, &["commit", "-am", "Main"]);
    let merge = Command::new("git")
        .current_dir(path)
        .args(["merge", "other"])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let tree = read(&runner, path).unwrap();
    assert!(!tree.view().can_commit);
    let n = id(&tree, Side::Conflict, "conflict");
    let diff = tree.diff(&runner, n).unwrap();
    assert!(!diff.partial);
    assert!(tree.stage(&runner, n, &diff.version, None).is_err());
    assert!(tree.commit(&runner, "no").is_err());
    assert_eq!(git(path, &["status", "--porcelain"]), "UU conflict");
}

#[test]
fn reading_working_changes_does_not_execute_repo_clean_filters() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    fs::write(path.join("file"), "original\n").unwrap();
    fs::write(path.join(".gitattributes"), "file filter=sentinel\n").unwrap();
    git(path, &["add", ".gitattributes", "file"]);
    git(path, &["commit", "-m", "Initial"]);
    fs::write(path.join("file"), "changed\n").unwrap();
    git(
        path,
        &["config", "filter.sentinel.clean", "touch filter-ran; cat"],
    );
    assert!(read(&runner, path).is_err());
    assert!(!path.join("filter-ran").exists());
}

#[test]
fn full_stage_rejects_an_alternate_index_that_captured_unreviewed_bytes() {
    // Give this test its own user-global Git config, without changing process
    // environment for concurrently running integration tests.
    if std::env::var_os("GG_TEST_ALTERNATE_STAGE").is_none() {
        let home = tempfile::tempdir().unwrap();
        let out = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "full_stage_rejects_an_alternate_index_that_captured_unreviewed_bytes",
                "--nocapture",
            ])
            .env("GG_TEST_ALTERNATE_STAGE", "1")
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path())
            .env("GIT_CONFIG_GLOBAL", home.path().join(".gitconfig"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let runner = fixture(path);
    fs::write(path.join("file"), "base\n").unwrap();
    fs::write(path.join(".gitattributes"), "file filter=test\n").unwrap();
    git(path, &["add", ".gitattributes", "file"]);
    git(path, &["commit", "-m", "Initial"]);
    git(
        path,
        &[
            "config",
            "--global",
            "filter.test.clean",
            "if test -n \"$GIT_INDEX_FILE\"; then cat >/dev/null; printf 'unreviewed\\n'; else cat; fi",
        ],
    );
    fs::write(path.join("file"), "reviewed\n").unwrap();
    let tree = read(&runner, path).unwrap();
    let n = id(&tree, Side::Unstaged, "file");
    let diff = tree.diff(&runner, n).unwrap();
    assert!(diff.text.contains("+reviewed"));
    // Only the alternate-index git add observes unreviewed bytes. A second
    // live diff still observes the original preview, but must not be enough.
    let error = tree.stage(&runner, n, &diff.version, None).unwrap_err();
    assert!(
        error.to_string().contains("different from the preview"),
        "{error}"
    );
    assert_eq!(tree.diff(&runner, n).unwrap().version, diff.version);
    assert_eq!(git(path, &["show", ":file"]), "base");
    assert!(git(path, &["diff", "--cached", "--name-only"]).is_empty());
}

#[test]
fn conflict_editor_target_is_a_live_regular_repository_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let runner = fixture(root);
    fs::write(root.join("note.txt"), "base\n").unwrap();
    git(root, &["add", "note.txt"]);
    git(root, &["commit", "-m", "base"]);
    git(root, &["switch", "-c", "side"]);
    fs::write(root.join("note.txt"), "side\n").unwrap();
    git(root, &["commit", "-am", "side"]);
    git(root, &["switch", "main"]);
    fs::write(root.join("note.txt"), "main\n").unwrap();
    git(root, &["commit", "-am", "main"]);
    let result = Command::new("git")
        .current_dir(root)
        .args(["merge", "side"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    let tree = read(&runner, root).unwrap();
    assert_eq!(tree.view().operation, Some("merge"));
    let entry = id(&tree, Side::Conflict, "note.txt");
    let target = tree.conflict_editor_target(&runner, entry).unwrap();
    assert_eq!(target, root.canonicalize().unwrap().join("note.txt"));
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::remove_file(&target).unwrap();
    std::os::unix::fs::symlink(outside.path(), &target).unwrap();
    assert!(tree.conflict_editor_target(&runner, entry).is_err());
    assert!(tree.open_conflict_editor(&runner, entry).is_err());
    fs::remove_file(&target).unwrap();
    assert!(tree.conflict_editor_target(&runner, entry).is_err());
    assert!(tree.open_conflict_editor(&runner, entry).is_err());
    fs::write(&target, b"binary\0").unwrap();
    assert!(tree.conflict_editor_target(&runner, entry).is_err());
    assert!(tree.open_conflict_editor(&runner, entry).is_err());
    fs::remove_file(&target).unwrap();
    fs::hard_link(outside.path(), &target).unwrap();
    assert!(tree.conflict_editor_target(&runner, entry).is_err());
    assert!(tree.open_conflict_editor(&runner, entry).is_err());
    fs::remove_file(&target).unwrap();
    fs::write(&target, "resolved\n").unwrap();
    git(root, &["add", "note.txt"]);
    assert!(tree.conflict_editor_target(&runner, entry).is_err());
    assert!(tree.open_conflict_editor(&runner, entry).is_err());
}
