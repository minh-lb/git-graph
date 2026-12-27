# GPUI Kit experiment (not a release)

Goal: evaluate whether reusable GPUI Kit components improve UI development without sacrificing the existing Git Graph workflows or performance. Start from closed PR #41 (`44d0580c`); keep the Tauri main branch and published v0.4.0 unchanged.

## Scope

- Pin GPUI Kit 1.0.0 with the official GPUI 0.3.0 backend; keep the resolved base, component and assets at 1.0.0. Do not conflate Kit with the alternate GPUI Fast backend.
- Initialize Kit and its window root, synchronize Kit theme with the saved workspace theme, use styled buttons for Open Repository, Recent and Find commits, and styled input/textarea components for commit search, ref search, branch forms and commit messages.
- Retain existing custom graph, virtualized history, diff rows, sidebar controls, and validated Git operations. This is an integration spike, not a full UI redesign.
- Do not publish binaries or change release workflow, package identity, main or tags. The public CI job uploads only synthetic screenshot/measurement evidence.

## Validate

Run existing Rust and native smoke checks on the four Ubuntu/macOS architectures. The Linux review flow exercises toolbar search, Ctrl+F, Enter, diff, staging and commit; Vietnamese smoke covers localization, and existing theme and workspace checks remain active.

The experimental verification workflow builds the optimized Kit executable on Ubuntu 24.04 amd64 and compares it directly to the checksum-pinned Tauri v0.4.0 installer on that same runner: ten alternating warm repo-open trials on the existing 514-commit, 65-branch fixture. Upload raw JSON and image calibration evidence, not the compiled executable. The harness additionally records coarse process-start-to-recents OCR latency (includes OCR and capture overhead) and post-open process-tree RSS/PSS after one second; RSS double counts shared pages and PSS may be unavailable. Before a migration decision, separately measure scrolling/diff and native macOS hardware and confirm full feature parity. Do not use synthetic Xvfb timing as a universal performance guarantee.

## Run locally (development only)

Follow the existing native build prerequisites, then `cargo run --locked --manifest-path desktop-gpui/Cargo.toml -- /path/to/repo`. Use a disposable repository or a read-only exploration workflow during evaluation; do not install over the Tauri release.
