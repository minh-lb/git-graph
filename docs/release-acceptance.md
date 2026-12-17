# 0.1.0 acceptance candidate (R-04)

**Result:** The CLI, interactive explorer, and native package smoke tests are ready for acceptance from source. This is not a public binary release.

## What to run

```sh
cargo build --locked --release
./target/release/git-graph --version
./target/release/git-graph --path /path/to/repository
```

Use this build’s explicit binary path. An unrelated project already distributes a package also named `git-graph`. See [installation and checksum guidance](install.md). Rust 1.85+ is needed to build; Git 2.43+ is required at runtime.

Try `b` to select a branch, `/` to search, `f` to filter, `Enter` for details, and `d` for file changes. The [recorded terminal acceptance](demo/acceptance.cast) uses four synthetic commits: it verifies an ordered merge, a Unicode rename against the first parent, then search, scope change, and clean exit. Replay with `asciinema play docs/demo/acceptance.cast`, or generate it from the exact binary:

```sh
python3 scripts/record-acceptance.py ./target/release/git-graph docs/demo/acceptance.cast
```

## Verified evidence

| Gate | Evidence |
| --- | --- |
| TC-01–30 | [Regression mapping](regression-evidence.md) and [Verify run](https://github.com/minh-lb/git-graph/actions/runs/49980747210): 64 Rust tests and 14 PTY groups, including offline/read-only behavior, graph crossings, reload and stale results, and terminal restoration. |
| TC-31 | [Native package run](https://github.com/minh-lb/git-graph/actions/runs/49980747164): 4/4. Each job ran all Rust tests, built with Rust 1.85, checked architecture and archive SHA-256, unpacked in an isolated prefix, ran the CLI and PTY suite, then removed only the installed binary. |
| TC-32 | [Performance report](performance.md): on the measured Linux x86_64 host, 500-commit TUI warm startup p95 156.7 ms; 10,000-commit navigation p95 0.88 ms. The two 100,000-commit fixtures finished and RSS was recorded. |
| Final functional demo | Built and run at source revision `aeed8a2e77fa8c3de3ea8510b77850a3a469efd9` (R-03 squash); R-04 adds evidence and documentation, not changes to the Rust source. The package workflow rechecks the final `main` revision. |

Native environment details from the package jobs:

| Target | Runner runtime | Git |
| --- | --- | --- |
| Linux x86_64 | Ubuntu 22.04, glibc 2.35 | 2.56.1 |
| Linux ARM64 | Ubuntu 22.04, glibc 2.35 | 2.56.1 |
| macOS Intel | 15.8.3 | 2.55.0 |
| macOS Apple Silicon | 15.8.3 | 2.56.1 |

## Limits and publication gate

- Native runtime evidence is limited to the environments above. macOS 13/14 and other OS/architecture combinations have not been accepted; the macOS 13 deployment setting is only a build setting. The measured performance is not a cross-platform guarantee. The checks exercise concrete cases, not every filesystem, locale or terminal emulator.
- Partial/promisor repositories remain intentionally unsupported. The program never fetches missing objects or mutates Git repositories.
- No public version tag or GitHub Release has been created. Public distribution requires approval of a license, name/coexistence policy, and signing/notarization decision. The package workflow verifies archives and reports their checksums, but intentionally does not retain a downloadable binary artifact for this public repository.
