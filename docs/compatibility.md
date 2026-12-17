# Foundation compatibility

## Baselines and what they mean

- **Rust:** Edition 2024, MSRV 1.85.0. CI checks the declared minimum on Ubuntu x64 alongside stable Rust builds on Ubuntu and macOS. Commit the lockfile; use Cargo's incompatible-Rust-version fallback when resolving new dependencies and verify with `cargo +1.85.0 test --locked --all-targets`.
- **Git:** 2.43 is the proposed minimum for the adapter. `python3 scripts/check-git-framing.py` tests discovery fields, ref record framing, tag peeling and topological log records on SHA-1 and SHA-256 fixtures. It accepts `GIT_GRAPH_COMPAT_GIT=/absolute/path/to/git` to test a particular build. The fixture passed with Git 2.43.0 and 2.56.1 on Linux x64. This is a protocol smoke test, not proof of all repository cases in the test plan.
- **OS:** Ubuntu 22.04 and macOS 13 remain release targets. CI runs on Ubuntu 22.04 x64 and macOS 15 ARM64. macOS 15 does not establish macOS 13 runtime support. Intel macOS and ARM64 Ubuntu remain pending runtime checks; GitHub lists `macos-15-intel` and `ubuntu-22.04-arm` as candidate standard runner labels. Reserve the full matrix for release acceptance rather than adding the additional jobs to every PR.

The protocol fixture uses a non-UTC offset so its expected bytes are stable. A recent Git build emitted `Z` for UTC `%aI`/`%cI`; consumers must accept both `Z` and numeric offsets.

## Dependency choices

The following candidates built together with the Rust 1.85.0 Linux x64 toolchain. A smoke probe exercised Clap parsing, grapheme count/display width, local time conversion, a Ratatui test-backend draw and the Crossterm key type. They are added to the main lockfile only as their modules use them.

| Concern | Candidate |
| --- | --- |
| CLI | clap 4.5.40 with derive |
| Terminal | ratatui 0.29.0 with crossterm 0.28.1 |
| Errors | thiserror 2.0.12 |
| Display | unicode-width 0.2.0 and unicode-segmentation 1.12.0 |
| Local calendar dates | chrono 0.4.41 |

Use Python 3 standard-library PTY support for terminal smoke tests rather than adding a runtime Rust PTY dependency. The cross-platform PTY cleanup gate is U-01; it is not established by this probe.
