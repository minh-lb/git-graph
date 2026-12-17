use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use git_graph::{explorer::Explorer, git::process::GitRunner};

const COMMITS: usize = 2_500;
const SAMPLES: usize = 30;

fn fixture(path: &Path) {
    assert!(
        Command::new("git")
            .current_dir(path)
            .args(["init", "-q", "-b", "main"])
            .status()
            .unwrap()
            .success()
    );
    let mut import = Command::new("git")
        .current_dir(path)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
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
