# Git Graph

A native Rust desktop app built with GPUI Kit for exploring Git history and managing branches on **macOS and Ubuntu**. See commit ancestry, branch and tag labels, changed files and diffs in one window. Git Graph opens from the desktop launcher; there is no command-line interface.

## Install

**Use a prebuilt installer from GitHub Releases.** No cloning, Rust, or Node.js needed. The published v0.4.0 installers below are the previous Tauri version; the native GPUI Kit source on main is version 0.5.0 and is not published until its release tag exists.

| System | Download v0.4.0 |
| --- | --- |
| Ubuntu x86-64 (`amd64`) | [Download .deb](https://github.com/minh-lb/git-graph/releases/download/v0.4.0/git-graph-0.4.0-ubuntu-amd64.deb) |
| Ubuntu ARM64 (`arm64`) | [Download .deb](https://github.com/minh-lb/git-graph/releases/download/v0.4.0/git-graph-0.4.0-ubuntu-arm64.deb) |
| Mac with Apple silicon (M-series) | [Download .dmg](https://github.com/minh-lb/git-graph/releases/download/v0.4.0/git-graph-0.4.0-macos-apple-silicon.dmg) |
| Mac with an Intel processor | [Download .dmg](https://github.com/minh-lb/git-graph/releases/download/v0.4.0/git-graph-0.4.0-macos-intel.dmg) |

For other versions, open [GitHub Releases](https://github.com/minh-lb/git-graph/releases) and choose the installer under **Assets**, not **Source code**.

### Ubuntu

1. If you're unsure which DEB to download, run `dpkg --print-architecture`.
2. Open the DEB with your package installer. If no installer opens, run the corresponding command from the folder where you downloaded it:

   ```sh
   # x86-64
   sudo apt install ./git-graph-0.4.0-ubuntu-amd64.deb
   # ARM64
   sudo apt install ./git-graph-0.4.0-ubuntu-arm64.deb
   ```

3. Open **Git Graph** from Applications.

### macOS

1. If you're unsure which DMG to download, open **Apple menu → About This Mac**. **Chip** means Apple silicon; **Processor** with Intel means Intel.
2. Open the DMG, drag **Git Graph** to **Applications**, and open it from Finder.

The macOS preview is ad-hoc signed and not notarized. Gatekeeper may block it; see [Apple's guidance](https://support.apple.com/en-us/102445).

### Before opening a repository

Run `git --version`. Git Graph needs **Git 2.43 or newer**. On Ubuntu, use [Git's installation guide](https://git-scm.com/install/linux) if the default package is too old. On Mac, try [Xcode Command Line Tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools). If that Git is too old and you use Homebrew, run `brew install git`; Git Graph can find Git in the standard Homebrew locations.

For download verification, use [SHA256SUMS.txt](https://github.com/minh-lb/git-graph/releases/download/v0.4.0/SHA256SUMS.txt).

## Use

The following describes the GPUI Kit app (source version 0.5.0). For v0.4.0, see [the versioned README](https://github.com/minh-lb/git-graph/blob/v0.4.0/README.md). Native GPUI builds support Ubuntu 22.04+ and macOS 15+. Before upgrading, copy any pending commit-message drafts from v0.4.0. Recent/pinned shortcuts import once, but old WebView drafts are not automatically imported; paste them into their matching worktrees after upgrading. The old data is not deleted.

Drag the divider beside **Branches** to resize the sidebar. Double-click the divider to reset its width, or focus it and use the arrow keys. Hide or reopen the sidebar from the toolbar. Git Graph remembers the sidebar width and visibility per repository. Use the moon/sun switch to toggle Dark/Light. The language menu switches between English and Tiếng Việt and remembers your choice. Branches, cached origin branches and tags can each collapse without changing the graph. Toolbar icons include tooltips and keyboard-accessible labels.

1. **Open Repository…** takes a local Git folder. Reopen or pin it under **Recent Repositories**; the app restores the previous graph view where the references still exist.
2. Use **Find branch/tag** and the branch sidebar to browse a branch. **All branches** is the default, and **Include origin** adds the remote-tracking refs already on disk. Nothing fetches automatically. **Load older commits** extends the view when more history is available.
3. Click a commit to expand its hash, author, parents, message and changed files directly below the row. Copy the commit hash from the details; use Find commits (Ctrl/Command+F) with author/date filters to search loaded history. Click a file to open its diff in a dialog. Use **Side by side** to switch from the unified view, and **Esc** to return to the graph.
4. Expand **Working Changes** just above the commit list to inspect staged, unstaged, untracked, and conflicted files. It shows the current local checkout even when the graph is filtered to a different branch. Inspect the diff, then stage or unstage a file, hunk or selected lines. Line selection is limited to supported text patches; binary, new/deleted or special files use whole-file actions where safe. Resolve conflicts with Git or your editor.
5. **Commit staged changes** commits the reviewed index only. It does not stage other edits or push, and normal commit hooks are respected. Refresh Working Changes if another tool modifies the repository.
6. **Compare** shows commits unique to either branch and file changes from the merge base. Diffs support **Unified** and **Side by side** in a full-width viewer.

### Sync and branch management

**Sync** shows the current branch, upstream, and ahead/behind counts. **Fetch origin** refreshes cached refs; **Pull** requires a clean worktree and fast-forward; **Push** is never forced. Configure non-interactive SSH or an HTTPS credential helper outside the app first. The app refuses transfers if a configured hook or repository-local worktree filter would make its operation unsafe; use Git in a terminal for those repositories.

After fetching, **Preview cleanup** selects candidates merged into the chosen base whose previously tracked origin branch disappeared. Select the branches and explicitly confirm. The app checks the preview again and excludes branches checked out in a worktree. Do not run concurrent Git mutations in another app while using these actions.

Create a branch from a selected commit locally or on the configured origin. **Manage selected branch** renames or safely deletes an origin branch; individual local rename/delete are deliberately not offered. Reviewed stale-local cleanup remains available. Origin rename requires atomic push support; protected branches may reject changes. Network actions are explicit, and the app sends no telemetry.

## Screenshot

![Native GPUI migration preview showing Git history](docs/demo/gpui-history.png)

![Native GPUI migration preview showing working diff](docs/demo/gpui-working-diff.png)

## Development

[Build from source and run tests](docs/development.md) · [Performance report](docs/performance.md)

[Native cutover design](docs/superpowers/specs/2026-12-28-gpui-kit-cutover.md)
