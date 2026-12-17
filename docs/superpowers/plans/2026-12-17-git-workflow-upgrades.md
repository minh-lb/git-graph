# Git Graph workflow upgrades

Goal: keep the user in their current repo, change set and Git context without hiding consequential actions.

| Wave | Scope | Acceptance |
| --- | --- | --- |
| 1. Browse and resume | Start screen with pinned and recent local repositories, one-click reopen, missing-folder recovery, remembered branch, commit, panels and diff mode. Searchable branch choice, loading/retry without clearing the current graph, keyboard focus and shortcuts. Reduce SVG DOM size before virtualizing. | Close and reopen with the same state; recover after moving a repo or removing a selected branch; benchmark 500 commits and 65 refs against the baseline. Preserve graph topology, scroll and contrast. |
| 2. Worktree and commits | Working Changes above history with staged, unstaged, untracked and conflicts. Unified and split diff with focus mode, same file/hunk on mode changes, line/hunk/file stage or unstage. Commit the staged index only. | Real Git fixtures including staged plus unstaged on the same file, selected added/deleted lines, changed-since-preview, untracked files, binary files, conflicts and hook failure. No implicit stage, no push, no checkout/reset. |
| 3. Synchronize and clean | Explicit Fetch Origin; show upstream, ahead/behind and last successful fetch. Pull only fast-forward on clean worktree. Nonforced Push, prompt for new upstream. Preview cleanup with merged base and missing formerly tracked origin; exclude checked-out worktree branches. | Bare disposable origin; verify pull refusal, nonforced push, no implicit fetch, no false stale positives, explicit effects and partial cleanup feedback. Never operate on a hosted user repository for tests. |
| 4. Review and history | Compare resolved branch tips using merge base, unique commits per side, changed files and diff. Load older history with explicit limits and intact lanes. | Divergence, no merge base, shallow history, selector at large ref count, loading and selection preserved, file diffs against chosen comparison. |
| 5. Native acceptance and handoff | End-to-end CI on Linux, native smoke on macOS, rerun benchmarks against final integrated build, independent review of each merge base to head. Record a full walkthrough using a synthetic local repo and origin. | Squash merge only with green required checks and no material blockers. Produce and review video after integration; send privately to the requester. Do not tag/publish a new app release without separate instruction. |

## Integration and safety

- Store sensitive working-tree and comparison handles in the native session, keyed by repository revision. Never trust arbitrary frontend paths, revision arguments or unchecked refspecs.
- Prefer old graph while asynchronous requests run; do not apply stale commit, branch or diff replies. Keep write operations serialized. Refresh views after successful writes; distinguish a completed write from a subsequent refresh error.
- Record pending repo and staged diffs without telemetry. Do not bypass Git hooks, remote protections, validation or prompts for consequential operations.
- Only measure diff and rendering with representative fixtures. Mark synthetic webview and native results separately; aim for p95 below 300 ms for the wide Chromium graph, not a CI timing gate on shared runners.

## Final walkthrough checklist

Open/reopen/pin repos; change theme and switch branch/search; restore selection; inspect Working Changes; toggle diff modes and focus; stage and unstage a file, hunk and individual line; commit only staged changes; fetch, pull and push against the test origin; compare branches, browse older history; preview and confirm cleanup. Include action labels and show exact before/after states. Verify the file decodes and matches the integrated build.
