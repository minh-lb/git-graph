# Verification and Acceptance Test Plan

Traceability: [requirements](requirements.md), [technical specification](technical-spec.md), [TUI specification](tui-spec.md). This plan defines tests to implement and execute; none of the Rust tests exist yet. All cases are required for supported release modes unless explicitly identified as conditional.

## 1. Test levels and tooling

- Unit: graph topology, parser, domain validation, selection/reducer, CLI options; use pure functions and fake repository port.
- Integration: temporary local Git repositories created by fixture builder; compare against independent Git plumbing commands, not implementation parser alone.
- Rendering: Ratatui TestBackend buffers and plain-output snapshots; semantic assertions complement visual snapshots.
- E2E: spawn binary in PTY (Unix), interact via keys/mouse/resize and inspect decoded screen; non-TTY subprocess tests for plain mode. Use bounded waits on observable state, not fixed sleeps.
- Performance: release binary and repeatable synthetic fixtures; record raw samples and environment.
- Cross-platform: same suite on macOS and Ubuntu, ARM64/x86_64; target-specific PTY smoke tests.

Fixtures use temporary directories, fixed user/email and explicit timestamps, local Git config isolated from developer machine, no signing/hooks/network, deterministic commits/tags, and cleanup on failure. Use git commit-tree for exact DAGs where appropriate. Build fixture oracle from raw commit objects (git cat-file -p) and independent rev-list/ref queries; compare ordered parents, reachable IDs, refs, file status and diff content. For shallow fixtures clone from local file transport during setup only, not application execution.

## 2. Functional cases

| ID | Requirement | Setup / action | Expected result |
| --- | --- | --- | --- |
| TC-01 | FR-01 | Open root, nested path, explicit path, space/Unicode directory | Same repository and reachable history. |
| TC-02 | FR-01 | Open linked worktree and bare repository | Correct HEAD and graph; no physical .git assumption. |
| TC-03 | FR-01,10 | Empty repository; detached HEAD; invalid path; missing Git | Empty success; detached history; actionable errors/exit 1. |
| TC-04 | FR-02 | Linear 5-commit DAG, skewed timestamps | Every node once, actual parent order and routes. |
| TC-05 | FR-02 | Divergence and two-parent merge | Both parents connect; branch lane terminates correctly. |
| TC-06 | FR-02 | Three+ parent octopus, criss-cross, disconnected roots | All distinct parent edges, no fabricated junctions. |
| TC-07 | FR-02 | 6 commits, limits 1/5/6/7 | Correct count/truncation, pending boundaries, exact-limit no false truncation. |
| TC-08 | FR-02 | Shallow clone depth 2 | Shallow marker, not true root; unavailable-parent diff labeled. |
| TC-09 | FR-02, NFR-07 | SHA-256 repo, repeated render, random valid DAGs | Full IDs parsed; deterministic layout; edge oracle passes. |
| TC-10 | FR-03 | Local/remote branch, annotated/lightweight/nested tags, noncommit tag, remote HEAD alias | Labels only on resolved commits; alias not independent scope; --all union deduplicated. |
| TC-11 | FR-03 | Exact, ambiguous, unknown branch selection | Correct scope or clear error; no arbitrary revision syntax. |
| TC-12 | FR-04 | Navigate graph with keyboard, mouse, page/home/end | Commit-only selection and correct scrolling; no out-of-bounds. |
| TC-13 | FR-04 | Resize 120×40 → 60×15 → 40×10 → 120×40 | Resize notice then recovery; selection retained. |
| TC-14 | FR-05 | Open multiline Unicode commit and merge details | Full ID, timestamps, author, message, ordered parents/refs match oracle. |
| TC-15 | FR-06 | Root, ordinary, merge and empty commit diffs | Correct explicit base; merge first parent; empty list handled. |
| TC-16 | FR-06 | Add/modify/delete/rename/type change, binary, filenames with tabs/LF/leading dash/invalid UTF-8 | Correct paths/status; old/new rename diff; no injection; binary label. |
| TC-17 | FR-06 | Diff exceeds byte or line cap | Truncation notice, bounded capture, process reaped. |
| TC-18 | FR-07 | Search by ID/author/subject/ref with case variants, no match, wrap | Literal matches, correct count, no claim about omitted history. |
| TC-19 | FR-08 | Author and inclusive local date filters, invalid date, clear | AND semantics; geometry unchanged; nonmatches not selectable; validation. |
| TC-20 | FR-08 | Select other branch, reload same scope, scope error | Scope reset/retained criteria per spec; old snapshot on failure. |
| TC-21 | FR-09 | Redirect stdout, non-TTY stdin, --plain, --ascii, NO_COLOR, closed pipe | No raw mode, no color on redirect, no escape injection, exit 0 on broken pipe. |
| TC-22 | FR-09,10 | --help/version outside repo; invalid flags; --all + --branch; limit 0/100001 | Help/version exit 0 without Git; invalid args exit 2. |
| TC-23 | FR-10 | Slow old detail then select new file/commit; reload races | Stale results never displayed; old requests cancelled/reaped. |
| TC-24 | FR-10, NFR-04 | PTY normal exit, Ctrl-C, handled Git error, injected unwind/setup failure | Restore termios, cursor, alternate screen and mouse; correct exit code. |
| TC-25 | NFR-01 | Record refs, HEAD, index and worktree hashes before/after all read actions | No changes; no new locks or Git state writes. |
| TC-26 | NFR-01 | Partial/promisor config or pack marker, unavailable objects | Explicit rejection/error; no network/transport attempts. |
| TC-27 | NFR-01 | External diff/textconv sentinel, pager, injected Git environment and path/revision option strings | Sentinel not executed; intended repo read; option-like branch not evaluated. |
| TC-28 | NFR-01,05 | Commit metadata/path with ESC/OSC, invalid UTF-8, wide glyphs | Safe rendering, no terminal control injection, layout stable. |
| TC-29 | NFR-03 | Slow/verbose fake Git child; malformed NUL records; 257 simultaneous lanes | Timeout/limit/parse error, bounded memory, child reaped; no missing edges silently. |
| TC-30 | NFR-05 | ASCII/no-color graph, filtered rows and crossing | Distinct nodes/edges/crossings and explicit non-color state indicators. |
| TC-31 | NFR-06 | Install archive and execute smoke suite per target | Correct architecture, Git dependency check, supported minimum OS runtime. |
| TC-32 | NFR-02,03 | Performance protocol below | Raw benchmark samples, p95 and RSS, documented result against target. |

## 3. Graph correctness oracle

For each fixture, compute expected reachable set and ordered parent relationships independently. Limit to first N topologically ordered commits from the reference traversal (allow different valid topological tie order; compare the chosen order's induced edges). Check:
1. Each loaded commit has exactly one node, every loaded parent below child.
2. Reconstruct routes from graph primitives and crossing/junction connectivity, verifying each distinct expected child-parent route and absence of extra connectivity. A shared lane segment may serve multiple incoming edges, but must terminate at the correct target.
3. Unloaded parent has a boundary, true root has none; shallow root never misclassified.
4. Identical input yields identical primitives; no connector-only row selectable.
5. Filtered graph uses unchanged primitives; viewport clipping does not mutate model.

Generate at least 100 seeded DAGs of 1–100 nodes with multiple parents and disconnected components, plus hand-authored regression fixtures. Preserve seed and input on failure. Add a fixture for every graph bug before fixing it. Snapshot tests are not a substitute for the reconstructed connectivity check.

## 4. Performance protocol

Fixtures: 500 linear commits; 10k linear and merge-heavy commits; 100k linear and merge-heavy commits; wide valid graph near lane guard. Build fixtures once, no network. Capture CPU, RAM, OS, Git/Rust version, release build SHA, graph shape and cache state. Startup = elapsed from spawn to first complete graph/plain output, with TUI measured via PTY; navigation = input to updated selected node on loaded 10k graph. Warm up five runs; record at least 30 startup samples and 100 navigation events; report p50/p95 and peak RSS. Include cold-cache observations only if controlled. Proposed p95 limits: 1s startup for 500 warm commits, 50ms navigation. Record 10k/100k load times and peak RSS; no crash, hang or silent topology loss. ResourceLimit on over-budget wide fixtures is expected, not a pass for ordinary within-budget fixtures.

## 5. CI and evidence gates

Run independently where possible:
```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
```

Use required checks for formatting, lint, tests and target builds. Run PTY tests serially per test environment if terminal resources conflict. Run full large-history benchmarks before release, not necessarily on every PR. CI must not report a skipped target as tested.

Every implementation PR includes a requirement/test ID mapping, final diff review, command results, CI link and, for UI changes, terminal screenshot/recording with scenario steps. Failures include fixture seed, platform, error and reproducible command. Release report contains actual results for TC-01–32, target matrix, known limitations, approved exceptions and artifact checksums. No unsupported test result may be marked passed.

## 6. Documentation verification versus runtime verification

At design time verify internal links, requirement/test traceability, CLI flag and default consistency and phase coverage. Git command framing smoke check is recorded in technical-spec.md; it is not application acceptance evidence. Full test execution begins with implementation.
