# Detailed Technical Specification

Companion to [requirements](requirements.md) and [design](design.md). Names below specify contracts, not mandatory verbatim Rust signatures. Keep a single Cargo package with a library and git-graph binary.

## 1. Module boundaries

| Module | Public responsibility |
| --- | --- |
| domain | ObjectId, RepoInfo, Commit, Reference, History, Boundary, ChangedFile, Diff; validated types; no I/O. |
| cli | Clap Args, mode/default resolution, exit codes. |
| app::repository | RepositoryPort trait and request/result types. |
| app::state / actions | State reducer, selection, filters, generation IDs, effects. |
| git::process | Execute bounded Git commands; cancellation, output parsing, environment isolation. |
| git::repository / refs / commits / diff | Implement repository port. |
| graph::layout / lane / model | Pure topology and routed display model. |
| tui::terminal / event / views / widgets | Terminal guard, input translation, renderer. |
| plain | Render graph model to a Write sink; no raw terminal mode. |

Dependency rule: graph depends on domain only; Git adapter implements application port; UI dispatches actions rather than invoking Git. main wires dependencies; lib exposes testable modules.

## 2. Data and port contracts

- ObjectId: lower-case hex, exactly 40 or 64 digits according to repository object format; opaque identity, not abbreviated. Reject mixed formats.
- RepoInfo: canonical Git directory, common directory, optional worktree root, object format, shallow flag, HEAD state (symbolic branch, detached ID or unborn branch). Keep OS-native paths.
- Commit: ID, ordered parents (allow deduplication of identical parent IDs for graph routing only; retain original order in detail), author/name/email, author and committer ISO timestamps, subject. Decode invalid metadata lossily only after parsing structural fields.
- History: generation, scope, ordered commits, ID lookup, ref labels, head, omitted-parent reasons, truncated flag. Immutable after successful load.
- Boundary: target ID if known, reason Limit / Shallow / Unavailable; unknown target must not be invented. A shallow boundary is not a true root.
- ChangedFile: status, old/new path bytes, optional rename score; diff selection uses stable file index within generation.
- Diff: commit, base (FirstParent(id) or EmptyTree), bytes/text lines, binary flag, truncation reason. No parsing of patch as executable content.

RepositoryPort operations: discover(path) → RepoInfo; load_history(repo, scope, limit, cancellation) → History; detail(repo, id) → CommitDetail; changed_files(repo, id, base) → list; diff(repo, id, base, selected_file) → Diff. Each returns typed errors, not UI strings. Fake port for app tests; real port for integration.

Error categories: GitMissing, InvalidRepository, UnsupportedRepository, InvalidRef, GitFailure, CorruptData, Timeout, Cancelled, ResourceLimit, Io, Terminal. Cancelled is not an error dialog for superseded requests. Runtime errors retain command kind, sanitized stderr and exit status, not secrets or shell command strings.

## 3. Git adapter

Use std::process::Command with OS-native argv, no shell. Run all Git invocations with explicit repository path, --no-pager and noninteractive environment. Resolve Git executable once per launch; never execute user-supplied executable names.

### Process safety

Clear repository/index/object environment overrides (including GIT_DIR, GIT_WORK_TREE, GIT_COMMON_DIR, GIT_INDEX_FILE, GIT_OBJECT_DIRECTORY, GIT_ALTERNATE_OBJECT_DIRECTORIES, GIT_NAMESPACE, GIT_CONFIG_PARAMETERS and injected GIT_CONFIG_COUNT/key/value entries), GIT_TRACE* and external diff overrides. Set GIT_TERMINAL_PROMPT=0, GIT_OPTIONAL_LOCKS=0, GIT_NO_REPLACE_OBJECTS=1 and LC_ALL=C for stable diagnostics. Do not override safe.directory. Force no external diff/textconv, no color, no pager and no signature display on relevant commands; disable fsmonitor where relevant. Trusted repository configuration is an explicit assumption, not a hostile-repository sandbox.

Detect partial/promisor configuration and promisor pack markers across the repository object directories before object walking; reject partial/promisor repositories or repositories whose offline nature cannot be established. Disable lazy fetch as defense in depth when supported. Never invoke fetch or transport. Verify this on minimum supported Git version; no supported-mode implicit network access. A corrupt non-promisor repository reports an error or a verified boundary rather than guessing.

Use a 30-second per-command timeout; read stdout/stderr concurrently, drain or close pipes on cancellation, kill and reap child, join readers. Use one bounded Git worker, bounded request queue (latest request per kind), and no per-commit subprocess in initial history. Suggested caps: history output 64 MiB, ref output 16 MiB, details 1 MiB, file list 8 MiB, stderr 64 KiB. Structural output overflow is a ResourceLimit error; diff can return a labeled partial result at complete line boundaries. Metadata display is bounded and sanitized. No background task may block terminal exit indefinitely.

### Discovery and refs

Run rev-parse with separate queries for --absolute-git-dir, --git-common-dir, --is-bare-repository, --show-object-format and --is-shallow-repository; --show-toplevel only in non-bare worktree. Resolve relative paths against command cwd. Query symbolic-ref -q HEAD and rev-parse --verify --end-of-options HEAD^{commit}; distinguish unborn HEAD from missing/corrupt HEAD by verifying branch/ref state. For bare repositories, cwd is valid even without a worktree.

Ref enumeration (illustrative argv after global options):

    for-each-ref --format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)%00 refs/heads refs/remotes refs/tags

Each record ends in NUL then LF; parse four fields plus LF, not a naive global NUL split. Ref names cannot contain LF/NUL. Resolve annotated tags recursively to commit targets, using full object ID plus ^{commit}; cache identical object resolutions; ignore tags targeting non-commits. Do not treat symbolic remote HEAD as a separate branch. Match branch names against enumerated refs; never pass arbitrary rev expressions from user input. Use captured full IDs for scope and labels. For very large ref sets, resolve annotated tags in bounded batches (cat-file batch or equivalent) instead of unbounded processes; failure must be explicit.

### History protocol

Send deduplicated validated scope IDs as LF-delimited stdin to Git (avoids OS argv length limits). Close stdin after writing. Skip command for empty scope.

    log --stdin --max-count=N --topo-order --no-decorate --no-color --no-show-signature -z --format=tformat:%H%x00%P%x00%an%x00%ae%x00%aI%x00%cI%x00%s --

N = requested limit + 1; exactly seven NUL-terminated fields per record; %P is space-separated IDs or empty. The extra record detects truncation and is not displayed. The ordering is child-before-parent, not global timestamp sorting. Validate node uniqueness and loaded parent position. Parser rejects missing/extra fields, invalid IDs and invalid timestamps. Read shallow IDs from the Git-resolved shallow path; Git may omit parents for shallow commits. Mark these as shallow boundaries even when %P is empty. If actual shallow parent IDs are needed, retrieve raw commit objects in a bounded batch; do not classify them as root or claim unavailable target IDs without evidence. For a loaded parent absent from retained rows: label Limit if known to be omitted by cap; otherwise verify object availability or report Unavailable. If history traversal itself fails, return GitFailure rather than silently fabricate partial history.

Use snapshot generation for refs/history/detail. A concurrent external ref move is not an atomic snapshot; resolve names before walking, discard mismatched generations and offer reload.

### Commit detail and diff

Fetch full message on demand by validated ID using show -s --format=%B --no-show-signature --no-color ID --; preserve line breaks, sanitize controls. Reuse parent order from loaded history. For shallow commit with unavailable parent, file/diff panel reports unavailable base; do not compare against empty tree. For root use diff-tree --root --no-commit-id -r; otherwise explicit parent/commit pair. Use --name-status -z -M --no-ext-diff --no-textconv --no-color for changed files; handle R and C records with two paths, ordinary status with one. Support status T; unknown valid Git status is displayed as such, not silently dropped.

For unified patch use git diff (or root diff-tree --root -p --no-commit-id -r) with --no-ext-diff --no-textconv --no-color -M and -- before paths, with global --literal-pathspecs. Use both old and new path for rename. Non-root merge default is first parent, never combined diff. Preserve OS-native bytes in argv, sanitize only for UI. Empty commit has empty file list; binary diff displays a label rather than raw binary payload. Cap at 2 MiB or 20k lines; if cap reached, stop child, mark truncated, do not treat as complete diff. Git nonzero exit without intentional cap/cancel is error.

## 4. Graph algorithm

Input: ordered commits plus explicit boundary metadata. Output: logical rows with node positions, edge endpoints and per-cell/routing primitives. Separate semantic edge list from visual segments.

Maintain ordered slots and map pending target → slot. Slot may be empty, active target or boundary. Keep stable slot positions for continuing lanes; choose lowest free slot deterministically for new lanes, but do not reuse a slot within a transition in a way that overwrites a pending edge. Trim only trailing inactive slots. Palette is fixed and deterministic per lane lifetime; no-color preserves topology. At each commit:
1. Resolve active slot for current ID or allocate independent slot. Emit node; identify incoming edges.
2. Retire current target. First parent reuses current slot when not already active. Additional distinct parents reuse existing targets or allocate free slots. Record one semantic edge per distinct parent pair.
3. Create transition rows for split/join: process parent routes in parent order, serialize competing horizontal routes into separate connector rows. Continue unrelated active lanes vertically; crossing glyph is distinct from a connected junction. Never join unrelated edges to save width.
4. At root terminate lane; at shallow boundary emit boundary marker instead. Preserve active lanes across unrelated commits. At end, route unresolved targets to labeled boundary rows.

Use a shared graph row model for both renderers. ASCII: node *, vertical |, horizontal -, split/join +, unrelated crossing x, boundary :; Unicode equivalents must remain single-column according to supported width policy. A visual crossing has no connectivity. Connector-only rows never map to a selectable ID. Edge path validation should reconstruct connectivity from emitted primitives and compare to the semantic oracle; do not test only the input-derived edge list.

Work example (edges child→parent): M→A,B; A→R; B→R; order M,A,B,R. After M targets [A,B]; after A [R,B]; after B [R]; after R empty. R has one node and both incoming routes. Test other valid order M,B,A,R independently. With limit 2, pending B/R terminate at Limit boundaries. For octopus merge, route each distinct parent on separate transition when needed.

Budget: at most 100k commits, maximum 256 simultaneously active lanes and 2 million emitted rows/routing primitives total as initial guardrails. If exceeded, return actionable ResourceLimit with smaller --limit suggestion (a single very wide merge may still exceed the bound). Never silently drop edges. Targets are revisable with benchmark evidence and updated requirements.

## 5. App execution and caching

Single UI thread owns AppState; worker produces typed messages. Use a standard bounded channel or equivalent; avoid async runtime unless proven necessary. Request key = generation + monotonic request ID + operation + commit/file/base. On scope reload increment generation and cancel old requests; when selecting a different commit/file, cancel or ignore previous detail result. Never display a response for a stale selection. Apply result only if key matches current pending key.

AppState: repository, scope, history state, selected commit ID, vertical/horizontal offsets, active view/focus, search text/matches, filter criteria, pending requests, error/status. Action reducer yields state changes and effects (load, cancel, quit). Rendering is side-effect free. Manual reload via r in graph; no polling.

Cache detail/file/diff by generation and key using a byte-budgeted LRU (initial total 16 MiB). Cache misses trigger lazy load; cache errors are retryable, not permanent. Clear on new generation. Do not keep every diff indefinitely. Plain mode uses the same history and layout, no UI worker necessary, and handles broken pipe.

Terminal guard must track each successful setup step (raw mode, alternate screen, cursor, mouse), undo in reverse order on drop and partial initialization failure. Use unwind panic strategy and guarded panic hook; avoid double panic. SIGKILL cannot be handled. Detect handled Ctrl-C in both modes; cleanup before process exit.

## 6. Dependencies and foundation decisions

Required crates: clap (derive), ratatui, crossterm (compatible backend), thiserror, Unicode display width/grapheme support and date/time parsing with local timezone. Use Cargo.lock and explicit rust-version, pin compatible versions after verifying minimal platform and current crate metadata. Proposed Rust edition 2024 if selected MSRV supports it; otherwise 2021. No serde/toml configuration in MVP. Test dependencies may include tempfile, snapshot and PTY utilities; choose only after demonstrating cross-platform support.

See [test plan](test-plan.md) for required command/graph fixtures and [implementation plan](implementation-plan.md) for blocking spikes. Command framing smoke-checked on Git 2.47.3 for a two-commit SHA-1 fixture; all other Git version/platform/security cases require execution during implementation.
