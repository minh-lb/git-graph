# Build, Compatibility and Release Plan

Scope: v0.1 native read-only git-graph binary. Distribution via GitHub Releases is the first target; crates.io/Homebrew are not required for MVP. This is a plan, not evidence of released binaries.

## 1. Compatibility matrix

| OS baseline (proposed) | Architecture | Rust target |
| --- | --- | --- |
| macOS 13+ | Apple Silicon | aarch64-apple-darwin |
| macOS 13+ | Intel | x86_64-apple-darwin |
| Ubuntu 22.04+ | ARM64 | aarch64-unknown-linux-gnu |
| Ubuntu 22.04+ | x86_64 | x86_64-unknown-linux-gnu |

Git 2.43+ proposed; Ubuntu's bundled Git may be older, so document the dependency and installation requirement rather than implying it is preinstalled at the correct version. Rust minimum version and dependency versions must be measured and recorded in F-02, then pinned with rust-version and Cargo.lock. Set an explicit macOS deployment target and build Linux against the supported glibc baseline; building on newer hosts alone does not verify older OS support.

Native runners are preferred. Cross-compilation can produce artifacts but cannot replace runtime smoke tests on each claimed target. Runner labels, availability, macOS deployment compatibility, and Ubuntu ARM64 environment are to be verified during foundation; avoid claiming unavailable runner configurations.

## 2. CI design

PR workflow: separate format/lint/test jobs when useful, target build matrix and native CLI/PTy smoke jobs on available platforms. Use least-privilege read permissions, Cargo.lock, pinned trusted actions, deterministic fixture setup, and no external credentials. Cache Cargo downloads/build outputs by OS/architecture/toolchain/lockfile; do not cache secrets. Fail on test errors, not merely missing output. Record skipped targets explicitly. Release build workflow uses reviewed source tag and release permissions only in publishing job.

Commands:
```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release --target TARGET
```

The TARGET value is replaced with the matrix target. Native test jobs must execute the binary built for that platform. Release builds must retain normal unwind support for terminal cleanup. Do not use panic=abort without changing the recovery contract.

## 3. Packaging and local installation

Archive naming: git-graph-v0.1.0-TARGET.tar.gz. Each archive contains git-graph, README/install notes, and license once approved. Generate SHA256SUMS covering all archives. Validate archive contents and executable architecture before publishing. Publish source tag, release notes, checksums, compatibility and known limitations. Signing/notarization strategy is a release decision; do not instruct users to bypass platform security checks.

Developer install after source exists:
```sh
cargo install --path . --locked
git-graph --version
git graph --help
```

Binary install (after downloading the correct archive and verifying its checksum): extract, create ~/.local/bin if needed, copy executable as ~/.local/bin/git-graph, make executable and add directory to PATH if absent. Never overwrite an existing unrelated git-graph binary without user approval. Verify git-graph --version and git graph --help. Cargo uninstall: cargo uninstall git-graph (if package name is confirmed); binary uninstall: remove only the installed executable. No application data files are created in MVP.

## 4. Release checklist

- [ ] Product requirements reviewed, all blocking decisions resolved.
- [ ] TC-01–32 results recorded; all supported targets pass required tests.
- [ ] Graph connectivity, no-mutation/offline and terminal restoration gates pass.
- [ ] Actual benchmark report linked; any target exception approved and disclosed.
- [ ] Git/Rust/OS compatibility and limitations documented.
- [ ] License and executable/package name conflicts resolved before public distribution.
- [ ] Version metadata and changelog match release tag.
- [ ] Native archives verified on claimed targets; checksums generated and checked.
- [ ] Installation and uninstall verified without overwriting unrelated executable.
- [ ] Final release diff and CI reviewed; evidence links attached.
- [ ] Publish versioned GitHub release only after approval.

If a target cannot be tested, omit its supported status and record the blocker rather than substituting a build-only claim. A private development build may precede public-release decisions, but must be labeled accordingly.

## 5. Release evidence template

| Field | Required value |
| --- | --- |
| Version / commit | Exact release tag and SHA |
| Environment | OS, architecture, Git, Rust and minimum versions actually tested |
| Test results | TC IDs, status, CI or execution evidence |
| Benchmarks | Fixture, raw data, p50/p95, RSS, comparison with target |
| Artifacts | Archive names, target, SHA-256 and smoke-test result |
| Exceptions | Explicit limitations, owner approval and follow-up |
| Review | Final diff and unresolved findings |

No release or benchmark result is claimed in this document. See [test plan](test-plan.md) for verification procedures.
