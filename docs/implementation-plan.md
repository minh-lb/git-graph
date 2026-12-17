# MVP Implementation Plan

This plan translates [requirements](requirements.md) into dependency-ordered work. Complete each milestone with executable evidence before merging its implementation PR. All IDs below are planning IDs, not existing GitHub issues.

## 1. Work breakdown

| Task | Dependency | Implementation deliverable | Acceptance / evidence |
| --- | --- | --- | --- |
| F-01 | Design approved | Initialize Cargo binary/library, module tree, README development commands, lockfile, CI | Format/lint/test/build checks pass; --help and --version outside repo (TC-22). |
| F-02 | F-01 | Verify Rust MSRV, dependency compatibility, minimum Git and OS versions, available runners; choose date/Unicode/PTY dependencies | Record tested versions, command framing and target availability; update release policy if baseline changes. |
| F-03 | F-01 | Domain types, error types, CLI parsing, TTY mode resolution | Unit tests for IDs, flags, limit and exit mapping (TC-22). |
| F-04 | F-02, F-03 | Bounded Git process runner, env isolation, cancellation and timeout | Fake child tests and sentinel tests (TC-26,27,29); no offline bypass. |
| F-05 | F-04 | Repository discovery, object format, shallow/partial detection | Real fixtures: nested, bare, worktree, detached/unborn, invalid path (TC-01–03,08,09,26). |
| F-06 | F-05 | Ref enumeration, tag peel, scope resolution and history parser | Independent Git oracle, limit probe, NUL parser, malformed output (TC-04,07,10,11,29). |
| G-01 | F-06 | Pure lane allocator, node/edge model, boundaries | Unit and fixture graph oracle (TC-04–09). |
| G-02 | G-01 | Transition routing, crossing, deterministic glyph mapping | Reconstructed connectivity tests; seeded DAGs; guardrails (TC-06,09,29,30). |
| G-03 | G-02 | Plain renderer, non-TTY fallback, ASCII/no-color, broken pipe | CLI integration and plain snapshots (TC-21,28,30). |
| U-01 | G-03 | Terminal guard and input translation; event loop/reducer | PTY cleanup and injected setup failure (TC-24). |
| U-02 | U-01 | Graph layout, selection, focus, mouse, viewport, resize | Snapshot + PTY cases (TC-12,13,30). |
| U-03 | U-02 | Worker, generation IDs, stale-result cancellation, manual reload | Race and timeout tests (TC-20,23,29). |
| U-04 | U-03 | Commit detail adapter, lazy cache and detail view | TC-14,23,28. |
| E-01 | U-03 | Branch/scope selector | TC-10,11,20. |
| E-02 | U-03 | Search and filter forms, matching, date handling | TC-18,19; geometry invariant. |
| E-03 | U-04 | Changed-file parser and diff adapter (root/merge/rename/binary/cap) | TC-15–17,25,27,28. |
| E-04 | E-03 | File list and diff view, cancellation and navigation | TC-15–17,23; PTY demo. |
| R-01 | E-01–04 | Full regression, no-mutation/offline evidence, accessibility and error audit | TC-01–30 executed on available target environments, with remaining platform checks assigned. |
| R-02 | R-01 | Performance fixtures and release build measurements | TC-32; investigate unmet budgets and record results. |
| R-03 | R-01 | Release matrix, archive/checksum, install/uninstall docs and native smoke tests | TC-31; all claimed targets verified. |
| R-04 | R-02, R-03 | Release acceptance report, changelog, review and version tag | All mandatory gates in [release plan](release-plan.md) satisfied. |

Independent tasks can be parallelized only after their dependencies and interface contracts are stable. Do not duplicate Git parsing or graph layout in the renderer.

## 2. Milestones and exit gates

1. Foundation (F-01–06): Rust package, tested Git adapter, CLI contracts and reproducible fixtures; no TUI required.
2. Graph (G-01–03): functional plain graph; semantic topology checks across merge and shallow fixtures.
3. TUI (U-01–04): interactive history and detail; stable selection, cancellation and terminal cleanup.
4. Explorer (E-01–04): branch, search/filter, changed files and diff; end-to-end acceptance scenarios.
5. Release (R-01–04): complete regression evidence, native target verification and distribution assets.

No implementation task may be marked complete solely because code compiles. Each task must have its acceptance evidence or be explicitly incomplete.

## 3. First implementation PR

Scope: F-01–03 only, optionally F-02 as separate spike if compatibility checks are substantial. Start with one Cargo package and a thin main/lib. No graph or TUI business logic yet. Create README development instructions and CI workflow that executes actual checks; do not create placeholder tests that always pass.

Deliverables: Cargo.toml, Cargo.lock, src/main.rs, src/lib.rs, src/cli.rs, domain/error scaffolding with concrete validation tests, CI, and a version/runner compatibility note under docs. Verify command behavior on a supported local environment; record untested architectures. F-04 onward follows only when process and domain contracts are agreed.

## 4. Definition of done (per implementation PR)

- [ ] Requirements and task/test IDs linked; scope and non-goals stated.
- [ ] Implementation reviewed against design and adjacent contracts.
- [ ] Relevant success, error, edge and regression tests added and executed.
- [ ] Formatting, lint, tests and build checks pass, or blocker explicitly reported.
- [ ] Final diff reviewed; no unrelated edits or unverified claims.
- [ ] CLI command outputs, CI links and terminal evidence for UI changes attached.
- [ ] Docs updated when behavior or constraints change.
- [ ] Review findings resolved before merge.

## 5. Risk register

| Risk | Impact | Mitigation / closure |
| --- | --- | --- |
| Incorrect graph crossing/junction | Incorrect history interpretation | G-02 connectivity oracle and seeded DAGs; blocking defect. |
| Git protocol variation / shallow boundaries | Incorrect parsing or false roots | F-02/F-06 fixtures on minimum supported Git; explicit boundary model. |
| Partial clone implicit fetch | Offline violation | Reject partial/promisor modes; TC-26 blocks release. |
| Unresponsive Git process or terminal corruption | Unusable terminal | F-04/U-01/U-03 bounds, cancellation, PTY cleanup. |
| Wide topology or huge diff | Excessive memory/latency | Guardrails with explicit errors/truncation; R-02 benchmarks. |
| macOS Intel / Ubuntu ARM64 runner availability | Incomplete platform support | Verify target access during F-02; release only tested targets, disclose gaps. |
| Package name or license conflict | Publication blocked | Resolve ownership/license before public release; local development unaffected. |

No time estimates are assumed. Re-estimate after F-02 with actual constraints. See [test plan](test-plan.md) for precise test cases and [release plan](release-plan.md) for distribution gates.
