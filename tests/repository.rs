use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::ffi::OsStringExt,
    path::Path,
    process::Command,
};

use git_graph::{
    domain::{Head, ObjectFormat},
    error::Error,
    git::{
        process::{Cancellation, GitRunner},
        repository::discover,
    },
};

fn git(cwd: &Path, args: &[&OsStr]) -> String {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("LC_ALL", "C")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn fixture(cwd: &Path, args: &[&str]) -> String {
    git(cwd, &args.iter().map(OsStr::new).collect::<Vec<_>>())
}

fn inspect(path: &Path) -> Result<git_graph::domain::RepoInfo, Error> {
    discover(&GitRunner::resolve()?, path, &Cancellation::default())
}

#[test]
fn nested_path_preserves_bytes_and_unborn_is_not_a_corrupt_ref() {
    let root = tempfile::tempdir().unwrap();
    // Apple filesystems can reject non-UTF-8 directory names. Exercise native
    // bytes on Linux and a Unicode path with the same LF framing on macOS.
    let name = if cfg!(target_os = "linux") {
        OsString::from_vec(b"repo\n\xffdir".to_vec())
    } else {
        OsString::from("repo\n界dir")
    };
    let worktree = root.path().join(name);
    fs::create_dir(&worktree).unwrap();
    fixture(&worktree, &["init", "-q", "-b", "main"]);
    let nested = worktree.join("nested");
    fs::create_dir(&nested).unwrap();
    let repo = inspect(&nested).unwrap();
    assert_eq!(repo.worktree.unwrap(), worktree.canonicalize().unwrap());
    assert_eq!(
        repo.head,
        Head::Unborn {
            branch: "refs/heads/main".into()
        }
    );

    fs::write(worktree.join(".git/refs/heads/main"), b"not a valid ref\n").unwrap();
    assert!(inspect(&nested).is_err());
}

#[test]
fn bare_sha256_repository_with_detached_head_is_discovered() {
    let root = tempfile::tempdir().unwrap();
    fixture(
        root.path(),
        &[
            "init",
            "-q",
            "--bare",
            "--object-format=sha256",
            "-b",
            "main",
        ],
    );
    let tree = fixture(root.path(), &["mktree"]);
    let commit = fixture(root.path(), &["commit-tree", tree.trim(), "-m", "Fixture"]);
    fixture(
        root.path(),
        &["update-ref", "--no-deref", "HEAD", commit.trim()],
    );
    let repo = inspect(root.path()).unwrap();
    assert!(repo.worktree.is_none());
    assert_eq!(repo.git_dir, root.path().canonicalize().unwrap());
    assert_eq!(repo.object_format, ObjectFormat::Sha256);
    assert!(matches!(repo.head, Head::Detached(id) if id.as_str() == commit.trim()));
}

#[test]
fn linked_worktree_shares_common_directory_and_reads_without_mutating_head() {
    let root = tempfile::tempdir().unwrap();
    fixture(root.path(), &["init", "-q", "-b", "main"]);
    fixture(
        root.path(),
        &["commit", "-q", "--allow-empty", "-m", "Fixture"],
    );
    let linked = root.path().join("linked");
    git(
        root.path(),
        &[
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-q"),
            OsStr::new("-b"),
            OsStr::new("side"),
            linked.as_os_str(),
        ],
    );
    let main = inspect(root.path()).unwrap();
    let linked_dot_git = fs::read(linked.join(".git")).unwrap();
    let repo = inspect(&linked).unwrap();
    assert_ne!(repo.git_dir, main.git_dir);
    assert_eq!(repo.common_dir, main.git_dir);
    assert_eq!(repo.worktree.unwrap(), linked.canonicalize().unwrap());
    assert_eq!(fs::read(linked.join(".git")).unwrap(), linked_dot_git);
    assert!(matches!(repo.head, Head::Symbolic { branch, .. } if branch == "refs/heads/side"));
}

#[test]
fn shallow_metadata_is_detected_before_loading_any_history() {
    let root = tempfile::tempdir().unwrap();
    fixture(root.path(), &["init", "-q", "-b", "main"]);
    fixture(
        root.path(),
        &["commit", "-q", "--allow-empty", "-m", "Fixture"],
    );
    let head = fixture(root.path(), &["rev-parse", "HEAD"]);
    fs::write(root.path().join(".git/shallow"), head).unwrap();
    assert!(inspect(root.path()).unwrap().shallow);
}

#[test]
fn unrelated_or_missing_directory_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    for path in [root.path().to_path_buf(), root.path().join("missing")] {
        assert!(matches!(inspect(&path), Err(Error::InvalidRepository)));
    }
}

#[test]
fn promisor_config_and_pack_markers_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    fixture(root.path(), &["init", "-q", "-b", "main"]);
    fixture(root.path(), &["config", "remote.origin.promisor", "false"]);
    assert!(inspect(root.path()).is_ok());
    fixture(root.path(), &["config", "remote.origin.promisor", "true"]);
    assert!(matches!(
        inspect(root.path()),
        Err(Error::UnsupportedRepository(_))
    ));
    fixture(
        root.path(),
        &["config", "--unset", "remote.origin.promisor"],
    );
    fixture(
        root.path(),
        &["config", "extensions.partialClone", "origin"],
    );
    assert!(matches!(
        inspect(root.path()),
        Err(Error::UnsupportedRepository(_))
    ));
    fixture(
        root.path(),
        &["config", "--unset", "extensions.partialClone"],
    );
    fs::write(
        root.path().join(".git/objects/pack/scan-only.promisor"),
        b"",
    )
    .unwrap();
    assert!(matches!(
        inspect(root.path()),
        Err(Error::UnsupportedRepository(_))
    ));
}

#[test]
fn alternate_object_stores_are_checked_recursively() {
    let root = tempfile::tempdir().unwrap();
    fixture(root.path(), &["init", "-q", "-b", "main"]);
    let alternate = root.path().join("external objects");
    let nested = root.path().join("nested");
    fs::create_dir_all(alternate.join("info")).unwrap();
    fs::create_dir_all(nested.join("pack")).unwrap();
    fs::write(
        root.path().join(".git/objects/info/alternates"),
        b"\"../../external objects\"\n",
    )
    .unwrap();
    fs::write(alternate.join("info/alternates"), b"../nested\n").unwrap();
    assert!(inspect(root.path()).is_ok());
    fs::write(nested.join("pack/scan-only.promisor"), b"").unwrap();
    assert!(matches!(
        inspect(root.path()),
        Err(Error::UnsupportedRepository(_))
    ));
}
