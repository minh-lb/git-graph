use std::{
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use git_graph::{explorer::Explorer, git::process::GitRunner};

const COMMITS: usize = 2_500;
const SAMPLES: usize = 30;

fn start_import(path: &Path) -> Child {
    assert!(
        Command::new("git")
            .current_dir(path)
            .args(["init", "-q", "-b", "main"])
            .status()
            .unwrap()
            .success()
    );
    Command::new("git")
        .current_dir(path)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap()
}

fn fixture(path: &Path) {
    let mut import = start_import(path);
    let mut input = import.stdin.take().unwrap();
    // Four short-lived branch tips merge into main in each five-commit group.
    for n in 1..=COMMITS {
        let lane = n % 5;
        let subject = if lane == 0 {
            format!("Merge work group {n}")
        } else {
            format!("Update listing {n}")
        };
        let name = if lane == 0 {
            "main".to_owned()
        } else {
            format!("topic-{lane}")
        };
        let file = format!("Listing number {n}\n");
        write!(
            input,
            "commit refs/heads/{name}\nmark :{n}\ncommitter Fixture <fixture@example.invalid> {} +0000\ndata {}\n{subject}\n",
            1_700_000_000 + n,
            subject.len(),
        )
        .unwrap();
        if n > 5 {
            let previous_main = n - if lane == 0 { 5 } else { lane };
            writeln!(input, "from :{previous_main}").unwrap();
        }
        if lane == 0 {
            for parent in n - 4..n {
                writeln!(input, "merge :{parent}").unwrap();
            }
        }
        write!(
            input,
            "M 100644 inline listing.txt\ndata {}\n{file}\n",
            file.len(),
        )
        .unwrap();
    }
    drop(input);
    assert!(import.wait().unwrap().success());
}

fn measure(mut operation: impl FnMut(), name: &str) {
    operation(); // Warm filesystem and executable caches before measuring.
    let mut values = Vec::<Duration>::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        operation();
        values.push(start.elapsed());
    }
    values.sort_unstable();
    let ms = |fraction: f64| {
        let rank = (SAMPLES as f64 * fraction).ceil() as usize;
        values[rank - 1].as_secs_f64() * 1000.0
    };
    println!(
        "{name}: p50={:.2} ms p95={:.2} ms n={SAMPLES}",
        ms(0.50),
        ms(0.95)
    );
}

#[test]
#[ignore = "opt-in performance measurement; run with --release --ignored --nocapture"]
fn benchmark_loaded_history_and_selected_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    fixture(path);
    let git = GitRunner::resolve().unwrap();
    let explorer = Explorer::open(&git, path, None).unwrap();
    let initial = explorer.view().unwrap();
    assert_eq!(initial.commits.len(), 500);
    assert!(initial.truncated);
    assert_eq!(initial.commits[0].parents.len(), 5);
    assert!(initial.lanes >= 5);
    let id = &initial.commits[0].id;

    measure(
        || {
            let explorer = Explorer::open(&git, path, None).unwrap();
            let view = explorer.view().unwrap();
            assert_eq!(view.commits.len(), 500);
        },
        "Open history (500 of 2500 commits)",
    );
    measure(
        || {
            let detail = explorer.detail(&git, id).unwrap();
            assert_eq!(detail.files[0].path, "listing.txt");
        },
        "Commit details and changed files",
    );
    measure(
        || {
            let patch = explorer.patch(&git, id, 0).unwrap();
            assert!(patch.text.contains("+Listing number 2500"));
        },
        "Read one file diff",
    );
}

const SIDE_BRANCHES: usize = 64;
const BRANCH_DEPTH: usize = 8;

fn wide_fixture(path: &Path) {
    let mut import = start_import(path);
    let mut input = import.stdin.take().unwrap();
    writeln!(
        input,
        "commit refs/heads/main\nmark :1\ncommitter Fixture <fixture@example.invalid> 1700000000 +0000\ndata 4\nRoot"
    )
    .unwrap();
    for branch in 0..SIDE_BRANCHES {
        for step in 0..BRANCH_DEPTH {
            let mark = 2 + branch * BRANCH_DEPTH + step;
            writeln!(
                input,
                "commit refs/heads/topic-{branch:02}\nmark :{mark}\ncommitter Fixture <fixture@example.invalid> {} +0000\ndata 4\nWork\nfrom :{}",
                1_700_000_000 + mark,
                if step == 0 { 1 } else { mark - 1 },
            )
            .unwrap();
        }
    }
    writeln!(
        input,
        "commit refs/heads/main\ncommitter Fixture <fixture@example.invalid> 1700010000 +0000\ndata 10\nWide merge\nfrom :1"
    )
    .unwrap();
    for branch in 1..=SIDE_BRANCHES {
        writeln!(input, "merge :{}", 1 + branch * BRANCH_DEPTH).unwrap();
    }
    drop(input);
    assert!(import.wait().unwrap().success());
}

#[test]
#[ignore = "opt-in performance measurement; run with --release --ignored --nocapture"]
fn benchmark_many_branches() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    wide_fixture(path);
    let git = GitRunner::resolve().unwrap();
    let explorer = Explorer::open(&git, path, None).unwrap();
    let view = explorer.view().unwrap();
    assert_eq!(view.refs.len(), SIDE_BRANCHES + 1);
    assert_eq!(view.commits.len(), 500);
    assert_eq!(view.commits[0].parents.len(), SIDE_BRANCHES + 1);
    assert!(view.lanes >= SIDE_BRANCHES);
    let branch = view
        .refs
        .iter()
        .position(|reference| reference.name == "topic-63")
        .unwrap();
    let selected_tip = &view.refs[branch].target;
    println!(
        "Wide fixture: {} refs, {} graph lanes, {} visible commits, {} graph rows",
        view.refs.len(),
        view.lanes,
        view.commits.len(),
        view.rows.len()
    );

    measure(
        || {
            let view = Explorer::open(&git, path, None).unwrap().view().unwrap();
            assert_eq!(view.refs.len(), SIDE_BRANCHES + 1);
            assert!(view.lanes >= SIDE_BRANCHES);
        },
        "Open history with 64 side branches",
    );
    measure(
        || {
            let view = explorer
                .rescope(&git, Some(branch))
                .unwrap()
                .view()
                .unwrap();
            assert_eq!(view.commits[0].id, *selected_tip);
            assert_eq!(view.commits.len(), BRANCH_DEPTH + 1);
            assert_eq!(view.lanes, 1);
        },
        "Switch from all branches to a single branch",
    );
}
