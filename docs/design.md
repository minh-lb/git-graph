# Git Graph — Software Design

- **Status:** Proposed; implementation has not started.
- **Scope:** MVP (v0.1).
- **Target platforms:** macOS and Ubuntu, ARM64 and x86_64.
- **Product:** A native Rust command-line Git history explorer with an interactive terminal UI (TUI).

This is the architecture overview. [Requirements](requirements.md) owns product behavior; [technical specification](technical-spec.md) and [TUI specification](tui-spec.md) define implementation contracts; [test plan](test-plan.md), [implementation plan](implementation-plan.md) and [release plan](release-plan.md) define delivery gates. Resolve any conflict by updating affected documents together.

## 1. Objective and scope

Enable developers to understand how commits, branches, merges and tags relate without leaving the terminal. The graph must represent actual commit ancestry, not infer relationships from branch names or timestamps.

The MVP is read-only and local. It supports history exploration, commit inspection, file changes, diffs, search, filters and plain-text output. No Git write operations, remote fetch, authentication, web server, telemetry or GUI are required.

Deferred: automatic refresh, arbitrary commit/branch comparison, checkout, cherry-pick, revert, merge, rebase and worktree management. Existing linked worktrees must still be readable in the MVP.

## 2. Functional requirements

| ID | Requirement | Acceptance criteria |
| --- | --- | --- |
| FR-01 | Repository discovery | Run from a repository root or nested directory; accept another path; handle linked worktrees, detached HEAD, empty and non-Git directories without crashing. |
| FR-02 | Commit graph | Render commits in child-before-parent topological order, with colored lanes and all available parent relationships, including multi-parent merges. Indicate history boundaries. |
| FR-03 | References | Display local branches, remote-tracking branches, commit-pointing tags and HEAD on their actual target commits. Provide a branch selector. |
| FR-04 | Navigation | Keyboard and mouse support; scroll vertically and horizontally; maintain selection by full commit ID when possible. |
| FR-05 | Commit details | Show full ID, author, author date, committer date, message, parent IDs and attached refs. |
| FR-06 | Changed files and diff | Show added, modified, deleted and renamed files; allow file selection and unified diff scrolling. Identify binary files and merge comparison base. |
| FR-07 | Search | Case-insensitive literal matching on commit hash, subject, author name/email and attached ref names within loaded history. Next/previous match, no-match feedback. |
| FR-08 | Filtering | Select a branch's reachable history; filter loaded commits by author and date. Preserve actual ancestry; dim and mark unmatched rows without removing them. |
| FR-09 | Plain output | Produce a readable noninteractive graph; support output redirection, optional ASCII rendering and no-color output. |
| FR-10 | Error handling | Display actionable Git/terminal errors, distinguish empty history from failure, return appropriate exit status and restore terminal state. |

## 3. CLI contract

| Command | Behavior |
| --- | --- |
| `git-graph` | Interactive graph of commits reachable from HEAD. |
| `git graph` | Equivalent invocation when the executable is on PATH. |
| `git-graph --all` | Include commits reachable from HEAD, local branches, remote-tracking branches and commit-pointing tags. |
| `git-graph --branch main` | Include commits reachable from the specified branch, not just commits unique to it. |
| `git-graph --limit 500` | Load at most 500 commits; default 500, integer range 1–100000. |
| `git-graph --path ~/Projects/app` | Select a repository directory; default current directory. |
| `git-graph --plain` | Print graph without entering alternate screen or raw mode. |
| `git-graph --ascii --no-color` | Disable Unicode graph glyphs and color respectively; flags apply in either mode. |
| `git-graph --help`, `--version` | Print information without requiring Git or a repository. |

`--all` and `--branch` are mutually exclusive. Branch resolution accepts an exact local or remote-tracking branch name; ambiguous or nonexistent names produce a clear error. With non-TTY stdin or stdout, automatically select plain mode; plain output disables color when stdout is redirected or NO_COLOR is set. TUI honors NO_COLOR but keeps distinct graph shapes. Errors go to stderr in plain mode.

Exit codes: 0 success (including empty history, closed pipe in plain mode and normal quit), 1 runtime/Git/repository error, 2 invalid arguments. Ctrl-C follows the platform's conventional interrupted status (130 where handled).

## 4. Terminal interaction

Illustrative layout (not an exact pixel specification):

```text
git-graph | example-project | HEAD: main | 500 commits
+-------+-----------+-----------------------------------------+
| Graph | Hash      | Subject / refs                          |
| *     | a81f9c2   | Merge feature/auth [HEAD -> main]       |
| |\    |           |                                         |
| | *   | b7d21e4   | Add login API [feature/auth]            |
| * |   | c3a14f8   | Update README                           |
| |/    |           |                                         |
| *     | 9d41a7e   | Initial commit                          |
+-------+-----------+-----------------------------------------+
| Selected commit: a81f9c2                                    |
| Author: Example Developer | Parents: c3a14f8, b7d21e4        |
+-------------------------------------------------------------+
  j/k Move  Enter Details  / Search  b Branches  d Diff  q Quit
```

| Input | Action |
| --- | --- |
| Up/Down or j/k | Move between commit rows (skip connector-only rows). |
| PageUp/PageDown, Home/End | Navigate the loaded history. |
| Left/Right | Horizontal scroll. |
| Enter | Open commit detail, or select focused item. |
| b | Open branch/scope selector. |
| /, n, N | Enter search, next match, previous match. |
| f | Open author/date filters. |
| d | Open changed-file list and diff viewer for selected commit. |
| r | Manually reload current scope. |
| Tab / Shift-Tab | Cycle focused panel. |
| Esc | Close overlay or return to graph. |
| ?, q, Ctrl-C | Help, quit from graph (back from detail), interrupt. |
| Mouse | Click to select, wheel to scroll focused panel. |

Use separate graph, detail, branch/filter/search and diff views driven by application state. Show loading, empty, error and truncated states explicitly. Keep current selection when resizing; below a proposed minimum of 60 columns × 15 rows, display a resize notice. Do not rely on color alone. Date filters use author date in local timezone (inclusive calendar dates); author filter matches name/email literally. Clear filters restores the loaded graph.

## 5. Architecture

```mermaid
flowchart TD
    CLI[CLI / Clap] --> APP[Application / State and use cases]
    TUI[TUI / Ratatui + Crossterm] --> APP
    PLAIN[Plain renderer] --> APP
    APP --> GRAPH[Graph engine / pure Rust]
    APP --> PORT[Git repository port]
    PORT --> ADAPTER[Git CLI adapter]
    ADAPTER --> REPO[(Local Git repository)]
    GRAPH --> MODEL[Domain types and render model]
    APP --> MODEL
```

| Component | Responsibility |
| --- | --- |
| CLI | Parse options, resolve mode and configuration, initialize application. |
| Application | Own state, selection, query/scope, cancellation, error and view transitions. |
| Domain | Commit, reference, object ID, history boundary and graph row models; no terminal or Git process dependencies. |
| Git adapter | Discover repository; resolve refs; load ordered commits, metadata, changed files and diff using Git CLI. |
| Graph engine | Pure deterministic lane allocation and edge routing from ordered commit IDs and parent IDs; no I/O. |
| TUI / plain renderer | Render the same graph model with different display strategies. |

Dependency direction: presentation and infrastructure depend on application/domain contracts; domain does not depend on infrastructure or UI. No database or network service.

### Technology decisions

| Decision | Rationale |
| --- | --- |
| Rust + Cargo | Native binaries, memory safety, straightforward distribution. |
| Ratatui + compatible Crossterm backend | Cross-platform rendering, input, alternate screen and test backend. |
| Clap | Typed CLI parsing and help. |
| Installed Git via std::process::Command | Reuse Git's repository and object semantics rather than reimplement them. |
| Custom graph engine | Precise control of layout, edges, boundaries and testability. |
| thiserror | Typed errors across layers. |
| serde / toml | Optional persistent configuration in a later iteration; no config file required for MVP. |

Proposed baseline: Git 2.43+; Ubuntu 22.04+ and macOS 13+. Pin compatible Rust dependencies and declare the minimum supported Rust version during foundation implementation. Validate these compatibility targets in CI; they are not verified yet.

## 6. Git data acquisition

Resolve the repository using Git rather than assuming a physical .git directory. Use argument arrays with `git -C <path>`; never build shell command strings. Repository discovery must distinguish missing Git, invalid path, unborn HEAD and invalid repository.

1. Discover repository location, HEAD state and object format using rev-parse and symbolic-ref.
2. Enumerate refs using for-each-ref with explicit fields and NUL delimiters; resolve annotated tags to commit targets (ignore or report non-commit tags). Ignore symbolic remote HEAD as an independent branch.
3. Resolve scope to full commit IDs; resolve branch names only against enumerated refs and validate full commit IDs. Use the captured IDs for history walking, not mutable ref names.
4. Load at most limit+1 commits in topological order (extra commit determines whether the limit truncates history). Use a fixed machine-readable format, e.g. `git log --stdin --max-count=N --topo-order --no-decorate --no-color --no-show-signature -z --format=tformat:%H%x00%P%x00%an%x00%ae%x00%aI%x00%cI%x00%s --`. Here N is limit+1; handle empty scope without invoking log and send deduplicated resolved IDs via stdin. Parse the exact record contract against real Git fixtures; reject malformed structural fields.
5. Fetch full message and file/diff detail on demand by full ID, not one subprocess per commit during initial load. Use an explicit parent-to-commit comparison; root uses empty-tree semantics. Default merge diff is first-parent comparison and clearly labeled.
6. For paths, use NUL-delimited name-status data with rename detection; keep raw pathname bytes separately from sanitized display text. Apply literal pathspecs and end-of-options boundaries when viewing a file. A renamed file diff includes both old and new paths.
7. Detect shallow repositories and incomplete object history. Mark shallow commits as boundaries even if Git omits their parents; never invent edges. Reject partial/promisor repositories in MVP before walking objects, and disable lazy fetch where supported as defense in depth.

Capture refs and commits as a best-effort snapshot, not an atomic view of the working repository. Manual refresh/reload replaces the snapshot; changes during loading may cause a retryable error. SHA-1 and SHA-256 full IDs are supported as opaque validated identifiers; abbreviated IDs are display-only.

### Domain model

```text
Commit { id, parents[], author_name, author_email,
         author_time, committer_time, subject }
Reference { full_name, display_name, kind, target_id }
History { commits[], refs[], head, boundaries, truncated }
GraphRow { commit_id?, cells[], connectors[], boundary? }
ChangedFile { status, old_path?, new_path? }
Diff { commit_id, base_id?, file, hunks, binary, truncated }
```

IDs and refs are immutable within a loaded snapshot. Do not store lane numbers inside Commit. Keep full messages, file details and diff data separately and lazily cache by snapshot/commit/file/base.

## 7. Graph engine

The graph is a DAG whose directed edges run from child to parent. Consume Git's child-before-parent topological ordering. A lane is a rendering slot for a pending parent target, not a permanent branch identity.

For each commit:

1. Find the lane targeting its ID; if none exists, open a lane for an independent head.
2. Emit a commit node and connect every incoming lane for this ID, coalescing duplicate targets.
3. For a non-root, continue the first parent in the current lane if that parent is not already active; route other parents into existing or new lanes. If a target is already active, route the edge to that lane.
4. For a true root, terminate its lane; for shallow roots, emit a boundary marker. Reuse free lanes deterministically; emit connector-only rows when required for unambiguous routing.
5. After the last loaded commit, emit boundary continuations for pending parents; distinguish limit and shallow/missing-object boundaries where known.

Maintain a target-to-lane map and ordered slots. Use deterministic color assignment tied to lane lifetime, not branch names. Preserve full edges when horizontally scrolling. Support criss-cross merges, independent roots, octopus merges, non-monotonic commit dates and repeated target coalescence. Avoid assigning semantic meaning to a lane's color.

**Invariants**

- Each loaded commit has exactly one node.
- Every available parent relationship has exactly one continuous route to its parent node; an unavailable parent terminates at an explicitly labeled boundary.
- No spurious parent edge, accidental junction, duplicate commit or fabricated merge is permitted.
- Output is deterministic for the same ordered history and settings.
- Connector rows must not be selectable as commits.

Search highlights and moves among loaded matches without changing ancestry. Author/date filters retain all commit rows and mark unmatched ones dimmed/nonselectable, preserving the graph geometry and count. Branch selection reloads the reachable graph for that scope. Search/filter never imply that a match does not exist outside loaded history.

Target layout cost: O(N × W + E) with N commits, E parent edges and W maximum concurrent lanes, excluding rendering and Git traversal. Render only viewport rows; store sparse routing primitives rather than full-width strings where practical. Benchmark wide graphs before claiming the target is met.

## 8. Reliability, performance and security

| Area | Proposed acceptance target |
| --- | --- |
| Startup | p95 ≤ 1 s for default 500-commit local history on reference SSD hardware (warm cache). |
| Interaction | p95 ≤ 50 ms for navigation on an already-loaded 10,000-commit graph. |
| Large history | Exercise 10,000 and 100,000-commit fixtures; no crash or unbounded loading. Record elapsed time, peak RSS and lane width. |
| Diff limits | Cap captured diff at 2 MiB or 20,000 lines, whichever comes first; show explicit truncation and binary status. |
| Responsiveness | Run Git work outside UI event loop; cancel obsolete requests, discard stale results using request IDs, enforce timeouts and reap child processes. |
| Terminal recovery | Restore cursor, raw mode, mouse capture and alternate screen on normal exit, handled errors, Ctrl-C and unwinding panics. SIGKILL and abrupt power loss cannot be recovered in-process. |
| Privacy | Local-only, no telemetry or credentials requested; never fetch or mutate Git state. |

Benchmark targets are proposed, not measured. Define reference hardware, OS, Git/Rust versions, fixture shape and cache state; publish raw measurements. Start with a 30-second Git subprocess timeout and a bounded commit-load budget; report explicit errors rather than silently discarding graph edges.

Do not invoke shells, hooks, external diff drivers, text conversion or pagers; explicitly disable external diff/textconv and color for parsed Git output. Set noninteractive Git environment, disable optional locks and replacement refs, and avoid inheriting Git environment overrides that redirect repository/index/object paths. Honor Git safe.directory checks. Support trusted local repositories only; do not promise a sandbox for hostile Git configuration. Sanitize terminal control characters (including ESC, OSC and C0/C1 controls), bound stdout/stderr and metadata, and use Unicode-aware display width. Never include credentials or raw terminal control sequences in logs. Verify that reading history and diffs leaves HEAD, refs, index and working tree unchanged.

## 9. Source structure

```text
git-graph/
  Cargo.toml
  Cargo.lock
  README.md
  docs/
    design.md
    requirements.md
    technical-spec.md
    tui-spec.md
    test-plan.md
    implementation-plan.md
    release-plan.md
  src/
    main.rs
    lib.rs
    cli.rs
    error.rs
    domain/
    app/
      state.rs
      actions.rs
      repository.rs
    git/
      repository.rs
      process.rs
      commits.rs
      refs.rs
      diff.rs
    graph/
      layout.rs
      lane.rs
      model.rs
    tui/
      event.rs
      terminal.rs
      views/
      widgets/
    plain.rs
  tests/
    fixtures/
    graph_test.rs
    git_test.rs
    cli_test.rs
    tui_test.rs
  .github/workflows/
    ci.yml
    release.yml
```

Use one crate with modules initially. Keep main.rs as a thin composition root; expose testable behavior through lib.rs. Extract additional crates only when a concrete reuse or build requirement appears.

## 10. Verification strategy

| Test level | Required coverage and evidence |
| --- | --- |
| Unit | Graph edge/node invariants, deterministic lanes, parser record boundaries, invalid arguments and state transitions. |
| Integration | Generate temporary real Git repositories and compare commit IDs, parent IDs, refs and diff content to independent Git queries. Test root, linear, divergent, two-parent and octopus merges, criss-cross, disconnected roots, tags, shallow history, detached/unborn HEAD, linked worktree and SHA-256 when supported. |
| Renderer | Snapshot Ratatui TestBackend and plain output; include narrow/wide terminals, Unicode, ASCII, no-color, many lanes and missing parent boundaries. |
| CLI / PTY | Exit codes, non-TTY fallback, nested paths, missing Git, keyboard/mouse navigation, search/filter/diff, resize and terminal restoration. |
| Security / resilience | Option injection, control characters, non-UTF-8 paths, rename/binary/large diffs, subprocess timeout, failed Git command, read-only and offline invariants. |
| Performance | Fixed synthetic graph fixtures at 500, 10k and 100k commits, including wide and merge-heavy topology; capture timings and RSS. |
| Compatibility | Build and smoke-test binaries on macOS and Ubuntu for ARM64 and x86_64; report untested targets explicitly. |

CI required checks:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
```

Tests must establish semantic correctness against Git, not merely compare graph screenshots. Retain failing fixtures and expected edge sets. Before merging implementation PRs, review the final diff, attach CI results and terminal screenshots or a recording for visible changes. A passing snapshot alone is insufficient evidence of graph correctness.

## 11. Build and release

| Platform | Rust target |
| --- | --- |
| macOS Apple Silicon | aarch64-apple-darwin |
| macOS Intel | x86_64-apple-darwin |
| Ubuntu ARM64 | aarch64-unknown-linux-gnu |
| Ubuntu x86_64 | x86_64-unknown-linux-gnu |

Build in a CI matrix using native runners where available, otherwise cross-compile and test on an actual target environment before claiming runtime support. Use a Linux build baseline compatible with the minimum supported Ubuntu/glibc version. Publish versioned archives and SHA-256 checksums on GitHub Releases after successful verification. Include installation instructions, minimum Git/OS requirements and known limitations.

Local development: `cargo install --path . --locked`. Homebrew and crates.io distribution are deferred until package-name availability, licensing and release ownership are confirmed. The executable name is proposed, not reserved.

## 12. Implementation milestones

| Phase | Deliverables | Exit criterion |
| --- | --- | --- |
| 1. Foundation | Cargo setup, CLI, Git adapter, domain types, CI | CLI tests and Git fixture integration pass. |
| 2. Graph engine | Lane algorithm, boundary handling, plain rendering | All topology invariants pass on representative fixtures. |
| 3. TUI | Graph panel, event loop, selection, details, terminal guard | Snapshot and PTY navigation/recovery tests pass. |
| 4. Explorer | Branch selector, search, filters, files, diff | FR-03 and FR-05 through FR-08 verified end-to-end. |
| 5. Release | Benchmark, platform matrix, installation, binaries | MVP requirements verified; release checks and evidence published. |

## 13. Open decisions and risks

- Confirm exact minimum Git/Rust/OS versions and available runner targets in phase 1.
- Validate graph lane crossing and unchanged filter geometry with fixtures before finalizing rendering rules.
- Validate rejection of partial/promisor repositories and offline guarantees for supported repositories.
- Confirm executable/package name and license before public distribution.
- Performance targets depend on actual graph shape, Git object availability and hardware; benchmark before publishing claims.

Do not expand the MVP into a Git mutation client without an explicit scope decision.

## References

- [Git log](https://git-scm.com/docs/git-log)
- [Git rev-parse](https://git-scm.com/docs/git-rev-parse)
- [Git for-each-ref](https://git-scm.com/docs/git-for-each-ref)
- [Git diff-tree](https://git-scm.com/docs/git-diff-tree)
- [Git diff](https://git-scm.com/docs/git-diff)
- [Ratatui backends](https://ratatui.rs/concepts/backends/)
- [Crossterm](https://github.com/crossterm-rs/crossterm)
- [Clap](https://docs.rs/clap/)
