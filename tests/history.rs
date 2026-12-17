use std::{path::Path, process::Command};

use git_graph::{
    domain::{BoundaryReason, History, HistoryLimit, RefKind, Scope},
    error::Error,
    git::{
        history::load_history,
        process::{Cancellation, GitRunner},
        repository::discover,
    },
};

fn git(cwd: &Path, args: &[&str]) -> String {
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
        .env("GIT_AUTHOR_DATE", "2024-01-01T00:00:00+00:00")
        .env("GIT_COMMITTER_DATE", "2024-01-01T00:00:00+00:00")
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

fn history(path: &Path, scope: Scope, limit: u32) -> Result<History, Error> {
    let runner = GitRunner::resolve()?;
    let cancel = Cancellation::default();
    let repo = discover(&runner, path, &cancel)?;
    load_history(
        &runner,
        &repo,
        scope,
        HistoryLimit::new(limit).unwrap(),
        &cancel,
    )
}

#[test]
fn merge_history_matches_independent_rev_list_for_both_object_formats() {
    for format in ["sha1", "sha256"] {
        let repo = tempfile::tempdir().unwrap();
        let cwd = repo.path();
        let object_format = format!("--object-format={format}");
        git(cwd, &["init", "-q", "-b", "main", &object_format]);
        git(cwd, &["commit", "-q", "--allow-empty", "-m", "Root"]);
        git(cwd, &["branch", "side"]);
        git(cwd, &["commit", "-q", "--allow-empty", "-m", "Main"]);
        git(cwd, &["checkout", "-q", "side"]);
        git(cwd, &["commit", "-q", "--allow-empty", "-m", "Side"]);
        git(cwd, &["checkout", "-q", "main"]);
        git(cwd, &["merge", "-q", "--no-ff", "-m", "Merge", "side"]);

        let data = history(cwd, Scope::Head, 20).unwrap();
        let oracle = git(cwd, &["rev-list", "--parents", "--topo-order", "HEAD"]);
        let found: Vec<_> = data
            .commits
            .iter()
            .map(|commit| {
                std::iter::once(commit.id.as_str())
                    .chain(commit.parents.iter().map(|id| id.as_str()))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        assert_eq!(found, oracle.lines().collect::<Vec<_>>());
        let graph = git_graph::graph::layout(&data).unwrap();
        let routing: Vec<_> = graph
            .edges
            .iter()
            .map(|edge| {
                let git_graph::graph::model::Endpoint::Commit(parent) = edge.endpoint else {
                    panic!("complete history unexpectedly routes to a boundary");
                };
                (
                    data.commits[edge.child].id.as_str(),
                    data.commits[parent].id.as_str(),
                )
            })
            .collect();
        let expected: Vec<_> = oracle
            .lines()
            .flat_map(|line| {
                let mut ids = line.split_ascii_whitespace();
                let child = ids.next().unwrap();
                ids.map(move |parent| (child, parent))
            })
            .collect();
        assert_eq!(routing, expected);

        assert_eq!(data.index.len(), 4);
        assert!(data.boundaries.is_empty());
        assert!(!data.truncated);

        let data = history(cwd, Scope::Head, 1).unwrap();
        assert_eq!(data.commits.len(), 1);
        assert_eq!(data.boundaries.len(), 2);
        assert!(data.truncated);
        assert!(
            data.boundaries
                .iter()
                .all(|b| b.reason == BoundaryReason::Limit)
        );
    }
}

#[test]
fn all_scope_peels_nested_tags_and_excludes_symbolic_and_non_commit_refs() {
    let repo = tempfile::tempdir().unwrap();
    let cwd = repo.path();
    git(cwd, &["init", "-q", "-b", "main"]);
    git(cwd, &["commit", "-q", "--allow-empty", "-m", "First"]);
    let first = git(cwd, &["rev-parse", "HEAD"]);
    git(cwd, &["tag", "-a", "-m", "Tag", "annotated"]);
    git(cwd, &["tag", "-a", "-m", "Nested", "nested", "annotated"]);
    git(cwd, &["tag", "-a", "-m", "Tree", "tree-tag", "HEAD^{tree}"]);
    git(
        cwd,
        &["update-ref", "refs/remotes/origin/main", first.trim()],
    );
    git(
        cwd,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git(cwd, &["branch", "origin/main"]);
    git(cwd, &["commit", "-q", "--allow-empty", "-m", "Second"]);
    let snapshot = history(cwd, Scope::All, 20).unwrap();
    assert_eq!(snapshot.commits.len(), 2);
    let tags: Vec<_> = snapshot
        .refs
        .iter()
        .filter(|r| r.kind == RefKind::Tag)
        .collect();
    assert_eq!(tags.len(), 2);
    assert!(tags.iter().all(|tag| tag.target.as_str() == first.trim()));
    assert!(!snapshot.refs.iter().any(|r| r.name.ends_with(b"/HEAD")));
    assert!(matches!(
        history(cwd, Scope::Branch("origin/main".into()), 20),
        Err(Error::InvalidRef(_))
    ));
    assert!(matches!(
        history(cwd, Scope::Branch("HEAD~1".into()), 20),
        Err(Error::InvalidRef(_))
    ));
    let remote = history(cwd, Scope::Branch("refs/remotes/origin/main".into()), 20).unwrap();
    assert_eq!(remote.commits.len(), 1);
    assert_eq!(remote.commits[0].id.as_str(), first.trim());
}

#[test]
fn distinguishes_unborn_history_and_shallow_boundary_without_inventing_parent() {
    let repo = tempfile::tempdir().unwrap();
    let cwd = repo.path();
    git(cwd, &["init", "-q", "-b", "main"]);
    assert!(history(cwd, Scope::Head, 3).unwrap().commits.is_empty());
    git(cwd, &["commit", "-q", "--allow-empty", "-m", "Parent"]);
    git(cwd, &["commit", "-q", "--allow-empty", "-m", "Shallow"]);
    std::fs::write(cwd.join(".git/shallow"), git(cwd, &["rev-parse", "HEAD"])).unwrap();
    let snapshot = history(cwd, Scope::Head, 3).unwrap();
    assert_eq!(snapshot.commits.len(), 1);
    assert_eq!(snapshot.boundaries.len(), 1);
    assert_eq!(snapshot.boundaries[0].reason, BoundaryReason::Shallow);
    assert_eq!(snapshot.boundaries[0].target, None);
}

#[test]
fn detail_reads_full_multiline_message_from_exact_object_in_both_formats() {
    use git_graph::git::detail::message;
    for format in ["sha1", "sha256"] {
        let repo = tempfile::tempdir().unwrap();
        let cwd = repo.path();
        git(
            cwd,
            &[
                "init",
                "-q",
                "-b",
                "main",
                &format!("--object-format={format}"),
            ],
        );
        git(
            cwd,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "Tiêu đề",
                "-m",
                "Dòng thứ nhất\nDòng thứ hai",
            ],
        );
        let loaded = history(cwd, Scope::Head, 5).unwrap();
        let id = &loaded.commits[0].id;
        git(cwd, &["commit", "-q", "--allow-empty", "-m", "New HEAD"]);
        let body = message(
            &GitRunner::resolve().unwrap(),
            cwd,
            id,
            &Cancellation::default(),
        )
        .unwrap();
        assert_eq!(body, "Tiêu đề\n\nDòng thứ nhất\nDòng thứ hai\n");
    }
}

#[test]
fn scope_resolution_accepts_exact_non_utf8_branch_bytes() {
    let repo = tempfile::tempdir().unwrap();
    let cwd = repo.path();
    git(cwd, &["init", "-q", "-b", "main"]);
    git(cwd, &["commit", "-q", "--allow-empty", "-m", "Root"]);
    let reference = b"refs/heads/raw-\xff";
    // Packed refs can preserve Git's raw names even on filesystems
    // that reject an invalid UTF-8 loose-ref filename (such as macOS CI).
    let tip = git(cwd, &["rev-parse", "HEAD"]);
    let mut packed = format!("# pack-refs with: sorted \n{} ", tip.trim()).into_bytes();
    packed.extend_from_slice(reference);
    packed.push(b'\n');
    std::fs::write(cwd.join(".git/packed-refs"), packed).unwrap();
    let selected = history(cwd, Scope::Branch(reference.to_vec()), 5).unwrap();
    assert_eq!(selected.commits[0].subject, "Root");
}

#[test]
fn diff_uses_root_and_first_parent_and_preserves_rename_paths() {
    use git_graph::git::diff::{Base, changes, patch};
    let repo = tempfile::tempdir().unwrap();
    let cwd = repo.path();
    git(cwd, &["init", "-q", "-b", "main"]);
    std::fs::write(cwd.join("old name.txt"), "original\n").unwrap();
    std::fs::write(cwd.join("binary"), [0xff, 0, 1]).unwrap();
    git(cwd, &["add", "."]);
    git(cwd, &["commit", "-qm", "Root"]);
    git(cwd, &["branch", "side"]);
    std::fs::write(cwd.join("main.txt"), "main\n").unwrap();
    git(cwd, &["add", "."]);
    git(cwd, &["commit", "-qm", "Main"]);
    git(cwd, &["checkout", "-q", "side"]);
    git(cwd, &["mv", "--", "old name.txt", "-new\tline\nname.txt"]);
    git(cwd, &["commit", "-qm", "Rename"]);
    git(cwd, &["checkout", "-q", "main"]);
    git(cwd, &["merge", "-q", "--no-ff", "-m", "Merge", "side"]);

    let history = history(cwd, Scope::Head, 10).unwrap();
    let runner = GitRunner::resolve().unwrap();
    let cancel = Cancellation::default();
    let merge = &history.commits[0];
    let base = Base::for_commit(&history, merge);
    let files = changes(&runner, cwd, &merge.id, &base, &cancel).unwrap();
    assert_eq!(files.len(), 1);
    let rename = &files[0];
    assert_eq!(rename.status, "R100");
    assert_eq!(rename.old.as_deref(), Some(b"old name.txt".as_slice()));
    assert_eq!(rename.path, b"-new\tline\nname.txt");
    let content = patch(&runner, cwd, &merge.id, &base, rename, &cancel).unwrap();
    assert!(content.text.contains("rename from old name.txt"));
    assert!(content.text.contains("rename to"));
    assert!(!content.truncated);

    let root = history.commits.last().unwrap();
    let files = changes(&runner, cwd, &root.id, &Base::Root, &cancel).unwrap();
    assert!(files.iter().all(|file| file.status == "A"));
    let binary = files.iter().find(|file| file.path == b"binary").unwrap();
    assert!(
        patch(&runner, cwd, &root.id, &Base::Root, binary, &cancel)
            .unwrap()
            .binary
    );
}

#[test]
fn real_patch_is_truncated_at_line_limit_without_cutting_a_line() {
    use git_graph::git::diff::{Base, changes, patch};
    let repo = tempfile::tempdir().unwrap();
    let cwd = repo.path();
    git(cwd, &["init", "-q", "-b", "main"]);
    std::fs::write(cwd.join("large.txt"), "complete line\n".repeat(25_000)).unwrap();
    git(cwd, &["add", "."]);
    git(cwd, &["commit", "-qm", "Large"]);
    let history = history(cwd, Scope::Head, 1).unwrap();
    let id = &history.commits[0].id;
    let runner = GitRunner::resolve().unwrap();
    let cancel = Cancellation::default();
    let files = changes(&runner, cwd, id, &Base::Root, &cancel).unwrap();
    let result = patch(&runner, cwd, id, &Base::Root, &files[0], &cancel).unwrap();
    assert!(result.truncated);
    assert_eq!(result.text.lines().count(), 20_000);
    assert!(result.text.ends_with("+complete line\n"));
}

#[test]
fn git_read_paths_leave_repository_unchanged_and_do_not_run_diff_helpers() {
    use git_graph::git::{
        detail::message,
        diff::{Base, changes, patch},
    };
    use std::{collections::BTreeMap, os::unix::fs::PermissionsExt};

    fn contents(root: &Path, dir: &Path, result: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                contents(root, &path, result);
            } else {
                result.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }

    let fixture = tempfile::tempdir().unwrap();
    let cwd = fixture.path().join("repo");
    std::fs::create_dir(&cwd).unwrap();
    let helper = fixture.path().join("sentinel.sh");
    let marker = fixture.path().join("called");
    std::fs::write(
        &helper,
        format!("#!/bin/sh\nprintf called > '{}'\n", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    git(&cwd, &["init", "-q", "-b", "main"]);
    git(&cwd, &["config", "diff.external", helper.to_str().unwrap()]);
    git(
        &cwd,
        &["config", "diff.sentinel.textconv", helper.to_str().unwrap()],
    );
    std::fs::write(cwd.join(".gitattributes"), "*.txt diff=sentinel\n").unwrap();
    std::fs::write(cwd.join("hello.txt"), "base\n").unwrap();
    git(&cwd, &["add", "."]);
    git(&cwd, &["commit", "-qm", "Base"]);
    std::fs::write(cwd.join("hello.txt"), "patched\n").unwrap();
    git(&cwd, &["add", "."]);
    git(&cwd, &["commit", "-qm", "Head"]);
    git(&cwd, &["tag", "sample"]);
    std::fs::write(cwd.join("untracked.txt"), "never touch me\n").unwrap();

    let mut before = BTreeMap::new();
    contents(&cwd, &cwd, &mut before);
    let history = history(&cwd, Scope::All, 10).unwrap();
    let runner = GitRunner::resolve().unwrap();
    let cancel = Cancellation::default();
    for commit in &history.commits {
        let base = Base::for_commit(&history, commit);
        assert!(
            !message(&runner, &cwd, &commit.id, &cancel)
                .unwrap()
                .is_empty()
        );
        for file in changes(&runner, &cwd, &commit.id, &base, &cancel).unwrap() {
            assert!(
                !patch(&runner, &cwd, &commit.id, &base, &file, &cancel)
                    .unwrap()
                    .text
                    .is_empty()
            );
        }
    }
    let mut after = BTreeMap::new();
    contents(&cwd, &cwd, &mut after);
    assert_eq!(
        before, after,
        "read actions changed refs/index/worktree or other repository files"
    );
    assert!(!marker.exists(), "an external diff or textconv helper ran");
}
