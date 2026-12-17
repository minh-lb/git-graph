# Regression evidence (R-01)

Scope: the read-only MVP on available GitHub Verify runners. See the [implementation plan](implementation-plan.md) and [acceptance cases](test-plan.md). This is not a release compatibility claim.

## Reproduce

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
python3 scripts/check-git-framing.py
python3 tests/pty/terminal.py ./target/release/git-graph
```

Run on the precise source revision being evaluated. Verify runs the unit/integration and native PTY suites on the named Ubuntu 22.04 and macOS 15 runner images, plus Rust 1.85 tests. Record the actual Git version and architecture from the logs, not the runner name alone.

## Cases and executable evidence

| Cases | Evidence |
| --- | --- |
| TC-01–03 | [Repository fixtures](../tests/repository.rs) and [CLI startup](../tests/cli.rs): nested, OS-native path, bare/worktree, detached/unborn, invalid path and missing Git. |
| TC-04–09 | [Graph tests](../tests/graph.rs), [Git history fixtures](../tests/history.rs): parent oracle, route reconstruction for 120 seeded DAGs, octopus/crossing, limits, SHA-1/SHA-256 and shallow markers. |
| TC-10–11 | [History fixtures](../tests/history.rs), [scope tests](../src/scope_tests.rs) and [PTY](../tests/pty/terminal.py): exact names, ambiguous names, tag rules, raw packed refs, scope changes and removal. |
| TC-12–13 | [Viewport tests](../src/viewport_tests.rs) and [PTY](../tests/pty/terminal.py): keyboard and mouse selection, skipping connectors/excluded rows, supported and too-small resizes. |
| TC-14–17 | [History fixtures](../tests/history.rs), [diff parser](../src/git/diff.rs) and [PTY](../tests/pty/terminal.py): exact object message, first-parent base, root, rename, unusual paths, binary and known line cap. |
| TC-18–20 | [Criteria tests](../src/criteria_tests.rs) and [PTY](../tests/pty/terminal.py): literal search, wrap, date validation, preserved geometry, manual reload success/failure and scope rollback. |
| TC-21–24 | [CLI fixtures](../tests/cli.rs), [worker tests](../src/worker_tests.rs), [terminal guard](../src/terminal.rs) and [PTY](../tests/pty/terminal.py): mode flags, closed pipes, stale/cancelled requests, Ctrl-C/quit, startup failure and injected setup/unwind cleanup. The injection tests use a synthetic terminal backend; normal restoration is checked on a real PTY. |
| TC-25–27 | [Read-only regression](../tests/history.rs), [repository fixtures](../tests/repository.rs) and [process runner tests](../src/git/process.rs): byte-compare all repository files before/after history, detail and patch reads; external diff/textconv sentinels remain unused; reject partial/promisor repositories and neutralize unsafe Git overrides. |
| TC-28–30 | [CLI](../tests/cli.rs), [graph tests](../tests/graph.rs), [process limits](../src/git/process.rs) and [PTY](../tests/pty/terminal.py): control handling, Unicode, resource limits, ASCII and independent color suppression. |

## Remaining release checks

- TC-31 (distribution targets, install and uninstall) and TC-32 (performance measurement) are separate tasks. This suite does not establish support on untested OS versions or architectures.
- Automated cases cover the concrete fixtures above. In R-04, record any case variants or target combinations that have not been independently exercised rather than implying exhaustive coverage.
