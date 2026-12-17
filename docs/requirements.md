# Software Requirements Specification — git-graph v0.1

Status: implementation baseline, pending approval through PR #1. This document owns product behavior. [Design](design.md) explains the architecture; [technical specification](technical-spec.md) and [TUI specification](tui-spec.md) refine it. [Test plan](test-plan.md) owns verification procedures.

## Product goal

A local Rust terminal application for developers who need to understand commit ancestry and inspect changes on macOS and Ubuntu. A user can enter a repository, run git-graph, identify a merge or branch divergence, inspect a commit and its diff, and exit without changing Git state.

## Scope and assumptions

- MVP: read-only, offline, Git CLI dependency, interactive TUI and noninteractive text output.
- Target: macOS 13+ and Ubuntu 22.04+, ARM64/x86_64; Git 2.43+ proposed (verify in foundation). No installation of system packages by the application.
- Repositories: standard non-bare, bare, nested paths, linked worktrees, detached/unborn HEAD, shallow history, SHA-1/SHA-256. Partial/promisor repositories are explicitly unsupported in MVP to preserve offline guarantees.
- English UI and documentation; Unicode commit metadata and paths supported, with safe rendering of invalid bytes.
- No network requests, account, database, persistent app configuration, auto-refresh, Git mutation or arbitrary branch/commit comparison.
- Working-tree status and uncommitted diff are out of scope.

## Functional requirements and acceptance

| ID | User-visible contract | Acceptance |
| --- | --- | --- |
| FR-01 | Open repository from current directory or explicit path; detect bare and linked worktrees. | Valid repository displays history or explicit empty state. Non-repository, missing executable, unsupported repository and invalid path give actionable errors. |
| FR-02 | Display child-before-parent graph; default HEAD scope; maximum loaded history. | Every loaded commit appears once and graph routes reflect ordered parents. Missing/omitted parents are labeled; no fake junction or root. |
| FR-03 | Show HEAD, local and remote-tracking branches, commit-pointing tags; branch selection. | Labels point at resolved target commits; branch scope equals reachable history. Detached HEAD is explicit. Non-commit tags do not appear as commit refs. |
| FR-04 | Navigate by keyboard and mouse; horizontal scroll; resize. | Selection is by full ID, never connector row. Selected commit remains visible after navigation; narrow window shows resize notice and quit still works. |
| FR-05 | Inspect selected commit. | Full ID, ordered parents, author name/email, author and committer timestamps, full message and refs are visible; no unavailable data fabricated. |
| FR-06 | Inspect changed files and unified diff. | Root compares against empty tree; merge compares against first parent only, labeled. Rename, binary, mode/type changes, empty diff and truncated diff have explicit states. |
| FR-07 | Search loaded history. | Literal case-insensitive match across ID, subject, author name/email and refs; next/previous wrap; no-match reports loaded scope. |
| FR-08 | Filter by author and inclusive local author dates; change branch scope. | Combined filters use AND; unmatched rows are retained dimmed to preserve topology. Only matching commits are selectable while filter active. Clearing restores rows and selection where possible. |
| FR-09 | Plain text mode and automatic non-TTY fallback. | No alternate-screen escapes or input waits; redirected stdout contains graph only, diagnostics stderr; ASCII and no-color work. |
| FR-10 | Recover from errors, cancel and quit safely. | No panic on expected errors, terminal restored after handled exits, stale asynchronous results ignored. |

## CLI rules

| Option | Contract |
| --- | --- |
| no arguments | HEAD reachable history; TUI only if stdin/stdout are terminals. |
| --all | HEAD + local/remote branches + commit-pointing tags, deduplicated. Excludes stash, reflogs and arbitrary refs. |
| --branch NAME | Exact local/remote-tracking branch; mutually exclusive with --all. Accept short or fully qualified name; reject ambiguous short names. |
| --limit N | Integer 1–100000 inclusive; default 500. Probe one extra commit. |
| --path DIRECTORY | Default current directory. Use OS-native path values. |
| --plain | Force plain mode. |
| --ascii | ASCII graph glyphs (not transliteration of metadata). |
| --no-color | Disable application colors; NO_COLOR presence also disables colors. Redirected stdout is uncolored. |
| --help / --version | No repository/Git prerequisite. |

Exit 0 success, including empty repository and normal quit; 1 runtime failure; 2 invalid CLI arguments; 130 handled Ctrl-C. Broken pipe in plain mode is a normal consumer closure (exit 0). Unknown branch is a runtime selection error (exit 1 at startup); invalid TUI filter stays in its dialog.

## User scenarios

- US-01: run git-graph inside a nested directory, use b to choose a branch, recognize a merge and open its commit details.
- US-02: search a commit by author or hash, apply date range, open a file diff, clear filter and continue exploration.
- US-03: pipe git-graph --all --ascii into a file; output remains readable and free of terminal control sequences.
- US-04: open a shallow repository; boundary indicators distinguish omitted history from true roots.
- US-05: open an empty repository or unsupported partial clone; receive a clear result without network access or mutation.

## Nonfunctional requirements

| ID | Requirement / gate |
| --- | --- |
| NFR-01 | No Git ref/index/worktree writes, remote calls, hooks, external diff/textconv or pagers during operation. Trusted local repositories only. |
| NFR-02 | Proposed p95 startup ≤1 s for warm 500-commit history; p95 navigation ≤50 ms on loaded 10k commits. Measure on documented reference hardware. |
| NFR-03 | Hard resource bounds: 100k displayed commits, 30 s Git command timeout, 2 MiB or 20k diff lines; bounded output and lane primitives; explicit error/truncation. |
| NFR-04 | Terminal recovery for normal quit, Ctrl-C, handled errors and unwinding panic; SIGKILL excluded. |
| NFR-05 | Graph works without color; readable ASCII fallback; minimum 60×15 interactive layout. |
| NFR-06 | Build and smoke-test on four target architectures/OS combinations before claiming support. |
| NFR-07 | Deterministic graph layout for identical ordered input. Semantic edge verification is mandatory. |

## Release acceptance

All FRs and NFRs must have executed evidence or an explicitly approved exception; NFR-01, graph correctness and terminal recovery cannot be waived for a supported release mode. Product defaults and proposed version/performance baselines may change only with an updated requirement and test. See [implementation plan](implementation-plan.md) for gates.
