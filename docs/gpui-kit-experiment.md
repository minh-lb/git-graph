# GPUI Kit experiment (historical, not a release)

This records the 2026-12-27 experiment before the subsequently authorized native cutover. See [cutover design](superpowers/specs/2026-12-28-gpui-kit-cutover.md).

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

## Initial benchmark (2026-12-27)

[Run 52112243738](https://github.com/minh-lb/git-graph/actions/runs/52112243738), [raw evidence](https://github.com/minh-lb/git-graph/actions/runs/52112243738/artifacts/17977412888), experiment commit `c60bfce`, Tauri v0.4.0, Ubuntu 24.04 amd64 under Xvfb/software graphics, ten alternating timed trials after one calibration per app:

| Metric | Tauri | GPUI Kit |
| --- | ---: | ---: |
| Visible repository opening p50 | 1079.5 ms | 187.5 ms |
| Visible repository opening p95 | 1113.5 ms | 191.0 ms |
| Median capture gap | 38.7 ms | 25.4 ms |
| Startup through OCR p50 (coarse) | 2573.3 ms | 1430.2 ms |
| Post-open process-tree RSS p50 | 741.4 MiB | 218.3 MiB |
| Post-open process-tree PSS p50 | 555.9 MiB | 196.2 MiB |

Four native verification matrix jobs and the benchmark passed. These results are for the specified fixture and VM only. They do not isolate the effect of Kit versus the earlier non-Kit GPUI branch. The package workflow identified missing license files in published dependency crates, and the follow-up provides exact upstream license notices with crate checksums and source commit provenance; public package uploads remain disabled. The release identity gate remains strict.

### Repeat trial

[Run 52114321123](https://github.com/minh-lb/git-graph/actions/runs/52114321123), [raw evidence](https://github.com/minh-lb/git-graph/actions/runs/52114321123/artifacts/17978133347), experiment head `acdac01`: 10 alternating samples, Tauri p50/p95 885.2/932.8 ms vs Kit 170.3/179.5 ms; startup through OCR 2207.8/944.9 ms; PSS 553.3/190.7 MiB. Native CI 5/5 and package 4/4 passed. These are experimental head results; do not attribute all improvement to Kit or extrapolate to macOS hardware or scroll/diff latency.
