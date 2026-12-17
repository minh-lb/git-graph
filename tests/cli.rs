use std::process::Command;

fn git_graph() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_git-graph"));
    command.current_dir(std::env::temp_dir()).env("PATH", "");
    command
}

#[test]
fn help_works_without_git() {
    let output = git_graph().arg("--help").output().unwrap();
    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Usage: git-graph")
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn version_works_without_git() {
    let output = git_graph().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim_end(),
        concat!("git-graph ", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn unexpected_arguments_return_usage_error() {
    for args in [
        &["--unknown"][..],
        &["--branch", "main", "--all"][..],
        &["--branch", ""][..],
        &["--limit", "0"][..],
        &["--limit", "100001"][..],
        &["--limit", "abc"][..],
        &["--path"][..],
    ] {
        let output = git_graph().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains("--help"));
    }
}

#[test]
fn valid_limit_flags_reach_runtime_instead_of_usage_error() {
    for limit in ["1", "100000"] {
        let output = git_graph().args(["--limit", limit]).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
    }
}

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-01-01T07:00:00+07:00")
        .env("GIT_COMMITTER_DATE", "2026-01-01T07:00:00+07:00")
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {:?}", output.stderr);
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn fixture() -> (tempfile::TempDir, [String; 2]) {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    git(repo.path(), &["config", "user.name", "Fixture"]);
    git(
        repo.path(),
        &["config", "user.email", "fixture@example.invalid"],
    );
    git(
        repo.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "--no-gpg-sign",
            "-m",
            "Root",
        ],
    );
    let root = git(repo.path(), &["rev-parse", "HEAD"]);
    git(
        repo.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "--no-gpg-sign",
            "-m",
            "Ghi chú\x1b]0;title\x07\u{009b}31m",
        ],
    );
    git(repo.path(), &["tag", "sample"]);
    let tip = git(repo.path(), &["rev-parse", "HEAD"]);
    (repo, [tip, root])
}

#[test]
fn redirected_history_uses_ascii_graph_but_preserves_unicode_metadata() {
    let (repo, [tip, root]) = fixture();
    let output = Command::new(env!("CARGO_BIN_EXE_git-graph"))
        .args(["--ascii", "--path"])
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let out = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].starts_with(&format!("* {}", &tip[..7])));
    assert!(lines[0].contains("Ghi chú"));
    assert!(lines[0].contains("sample"));
    assert!(lines[1].starts_with(&format!("* {}", &root[..7])));
    assert!(out.chars().all(|c| c == '\n' || !c.is_control()));
    assert!(output.stderr.is_empty());
}

#[test]
fn limit_and_empty_repositories_are_explicit_success_states() {
    let (repo, _) = fixture();
    let output = Command::new(env!("CARGO_BIN_EXE_git-graph"))
        .args(["--plain", "--ascii", "--limit", "1", "--path"])
        .arg(repo.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(
        out.lines()
            .any(|line| line.starts_with(':') && line.contains("limit")),
        "{out}"
    );

    let empty = tempfile::tempdir().unwrap();
    git(empty.path(), &["init", "-q", "-b", "main"]);
    let output = Command::new(env!("CARGO_BIN_EXE_git-graph"))
        .arg("--path")
        .arg(empty.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("No commits")
    );
}

#[test]
fn a_closed_output_consumer_exits_successfully() {
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        process::Stdio,
    };
    let (repo, _) = fixture();
    let (reader, writer) = UnixStream::pair().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_git-graph"))
        .arg("--path")
        .arg(repo.path())
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
}

#[test]
fn all_scope_reports_limit_even_if_omitted_commits_are_disconnected() {
    let (repo, _) = fixture();
    let path = repo.path();
    let first_root = git(path, &["rev-parse", "HEAD^"]);
    git(path, &["update-ref", "refs/heads/main", &first_root]);
    git(path, &["tag", "-d", "sample"]);
    let tree = git(path, &["rev-parse", "HEAD^{tree}"]);
    let other_root = git(path, &["commit-tree", &tree, "-m", "Disconnected"]);
    git(path, &["update-ref", "refs/heads/other", &other_root]);

    let output = Command::new(env!("CARGO_BIN_EXE_git-graph"))
        .args(["--plain", "--all", "--limit", "1", "--path"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(out.contains("history limit"), "{out}");
}
