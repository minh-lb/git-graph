use git_graph::{desktop::RepositoryView, git::process::GitRunner};
use std::{path::Path, process::Command};

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn opens_real_history_filters_by_loaded_branch_and_reads_selected_patch() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(dir.join("README.md"), "first\n").unwrap();
    git(dir, &["add", "README.md"]);
    git(dir, &["commit", "-qm", "initial"]);
    git(dir, &["branch", "base"]);
    std::fs::write(dir.join("README.md"), "second\n").unwrap();
    git(dir, &["commit", "-qam", "edit"]);
    let runner = GitRunner::resolve_desktop().unwrap();
    let repository = RepositoryView::open(&runner, dir).unwrap();
    let edit = repository
        .view
        .commits
        .iter()
        .find(|row| row.subject == "edit")
        .unwrap();
    let detail = repository.detail(&runner, &edit.id).unwrap();
    assert_eq!(detail.files[0].path, "README.md");
    assert!(
        repository
            .patch(&runner, &edit.id, 0)
            .unwrap()
            .text
            .contains("+second")
    );
    let base = repository
        .view
        .refs
        .iter()
        .position(|reference| reference.name == "base")
        .unwrap();
    let main = repository
        .view
        .refs
        .iter()
        .position(|reference| reference.name == "main")
        .unwrap();
    let comparison = repository.compare(&runner, base, main).unwrap();
    assert_eq!(comparison.compare_only[0].id, edit.id);
    assert!(comparison.base_only.is_empty());
    git(dir, &["branch", "-f", "base", "HEAD"]);
    assert_eq!(comparison.files[0].path, "README.md");
    assert!(
        repository
            .compare_patch(&runner, &comparison, 0)
            .unwrap()
            .text
            .contains("+second")
    );
    assert!(repository.compare_patch(&runner, &comparison, 1).is_err());
    git(dir, &["branch", "-f", "base", "HEAD^"]);
    let scoped = repository.branch(&runner, Some(base)).unwrap();
    assert_eq!(scoped.view.head, "main");
    assert_eq!(scoped.view.commits.len(), 1);
    assert!(scoped.detail(&runner, &edit.id).is_err());
    assert!(
        !scoped
            .origin(&runner, true)
            .unwrap()
            .view
            .commits
            .is_empty()
    );
}

#[test]
fn working_tree_review_never_stages_a_changed_preview() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(dir.join("config.txt"), "initial\n").unwrap();
    git(dir, &["add", "config.txt"]);
    git(dir, &["commit", "-qm", "initial"]);
    std::fs::write(dir.join("config.txt"), "reviewed\n").unwrap();
    let runner = GitRunner::resolve_desktop().unwrap();
    let repo = RepositoryView::open(&runner, dir).unwrap();
    let working = repo.working(&runner).unwrap();
    let entry = working.view().entries[0].id;
    let preview = working.diff(&runner, entry).unwrap();
    std::fs::write(dir.join("config.txt"), "unreviewed\n").unwrap();
    assert!(
        working
            .stage(&runner, entry, &preview.version, None)
            .is_err()
    );
    let latest = repo.working(&runner).unwrap();
    assert!(!latest.view().can_commit);
    let entry = latest.view().entries[0].id;
    let preview = latest.diff(&runner, entry).unwrap();
    latest
        .stage(&runner, entry, &preview.version, None)
        .unwrap();
    assert!(repo.working(&runner).unwrap().view().can_commit);
}

#[test]
fn working_tree_selected_patch_rows_leave_other_changes_unstaged() {
    use git_graph::git::working::Side;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "fixture@example.invalid"]);
    std::fs::write(dir.join("config.txt"), "base\n").unwrap();
    git(dir, &["add", "config.txt"]);
    git(dir, &["commit", "-qm", "initial"]);
    std::fs::write(dir.join("config.txt"), "base\nkeep\nlater\n").unwrap();

    let runner = GitRunner::resolve_desktop().unwrap();
    let repo = RepositoryView::open(&runner, dir).unwrap();
    let tree = repo.working(&runner).unwrap();
    let id = tree.view().entries[0].id;
    let diff = tree.diff(&runner, id).unwrap();
    let lines: Vec<_> = diff.selectable_lines().collect();
    assert_eq!(
        lines
            .iter()
            .map(|&i| diff.text.split_terminator('\n').nth(i).unwrap())
            .collect::<Vec<_>>(),
        ["+keep", "+later"]
    );
    tree.stage(&runner, id, &diff.version, Some(&lines[..1]))
        .unwrap();

    let tree = repo.working(&runner).unwrap();
    let entry = tree
        .view()
        .entries
        .iter()
        .find(|entry| entry.side == Side::Staged)
        .unwrap();
    let diff = tree.diff(&runner, entry.id).unwrap();
    assert!(diff.text.contains("+keep"));
    assert!(!diff.text.contains("+later"));
    let rows = diff.selectable_lines().collect::<Vec<_>>();
    tree.unstage(&runner, entry.id, &diff.version, Some(&rows))
        .unwrap();
    assert!(!repo.working(&runner).unwrap().view().can_commit);
}

#[test]
fn committing_staged_changes_refreshes_history_without_staging_other_files() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "fixture@example.invalid"]);
    git(dir, &["commit", "--allow-empty", "-qm", "initial"]);
    std::fs::write(dir.join("staged.txt"), "in commit\n").unwrap();
    std::fs::write(dir.join("untracked.txt"), "not in commit\n").unwrap();
    git(dir, &["add", "staged.txt"]);

    let runner = GitRunner::resolve_desktop().unwrap();
    let repo = RepositoryView::open(&runner, dir).unwrap();
    let working = repo.working(&runner).unwrap();
    let other = tempfile::tempdir().unwrap();
    git(other.path(), &["init", "-q", "-b", "main"]);
    git(other.path(), &["config", "user.name", "Test"]);
    git(
        other.path(),
        &["config", "user.email", "fixture@example.invalid"],
    );
    git(
        other.path(),
        &["commit", "--allow-empty", "-qm", "another repo"],
    );
    let other = RepositoryView::open(&runner, other.path()).unwrap();
    assert!(matches!(
        other.commit_staged(&runner, &working, "wrong repository"),
        Err(git_graph::error::Error::InvalidRepository)
    ));
    let outcome = repo
        .commit_staged(&runner, &working, "Ship\n\nDetailed message")
        .unwrap();
    let refreshed = outcome.history.unwrap();
    let commit = refreshed
        .view
        .commits
        .iter()
        .find(|commit| commit.id == outcome.id)
        .unwrap();
    let detail = refreshed.detail(&runner, &commit.id).unwrap();
    assert_eq!(commit.subject, "Ship");
    assert!(detail.message.contains("Detailed message"));
    assert_eq!(
        detail
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["staged.txt"]
    );
    let working = outcome.working.unwrap();
    assert_eq!(working.view().entries[0].path, "untracked.txt");
    assert!(!working.view().can_commit);
}
