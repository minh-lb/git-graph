# Git Graph

A desktop app for exploring Git history and managing branches on **macOS and Ubuntu**. See commit ancestry, branch and tag labels, changed files and diffs in one window. Git Graph opens from the desktop launcher; there is no command-line interface.

## Install

**Use a prebuilt installer from GitHub Releases.** No cloning, Rust, or Node.js needed.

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

The interface below is for v0.4.0 and newer. v0.3.0 does not include inline commit details, the new Working Changes row, or the language switcher.

Drag the divider beside **Branches** to resize the sidebar. Double-click the divider to reset its width, or focus it and use the arrow keys. Close the sidebar with its **×** button and reopen it from the toolbar. Git Graph remembers the sidebar width and visibility per repository. Use the moon/sun switch to toggle Dark/Light. The language menu switches between English and Tiếng Việt and remembers your choice. Branches, cached origin branches and tags can each collapse without changing the graph. Toolbar icons include tooltips and keyboard-accessible labels.

1. **Open Repository…** takes a local Git folder. Reopen or pin it under **Recent Repositories**; the app restores the previous graph view where the references still exist.
2. Use **Graph branch** and its search to browse a branch. **All branches** is the default, and **Include origin** adds the remote-tracking refs already on disk. Nothing fetches automatically. **Load older commits** extends the view when more history is available.
3. Click a commit to expand its details and changed files directly below the row. Click a file to open its diff in a dialog. Use **Side by side** to switch from the unified view, and **Esc** to return to the graph.
4. Expand **Working Changes** just above the commit list to inspect staged, unstaged, untracked, and conflicted files. It shows the current local checkout even when the graph is filtered to a different branch. Inspect the diff, then stage or unstage a file, hunk or selected lines. Line selection is limited to supported text patches; binary, new/deleted or special files use whole-file actions where safe. Resolve conflicts with Git or your editor.
5. **Commit staged changes** commits the reviewed index only. It does not stage other edits or push, and normal commit hooks are respected. Refresh Working Changes if another tool modifies the repository.
6. **Compare** shows commits unique to either branch and file changes from the merge base. Working and comparison diffs also support **Unified**, **Side by side**, and **Full width**.

### Sync and branch management

**Sync** shows the current branch, upstream, and ahead/behind counts. **Fetch origin** refreshes cached refs; **Pull** requires a clean worktree and fast-forward; **Push** is never forced. Configure non-interactive SSH or an HTTPS credential helper outside the app first. The app refuses transfers if a configured hook or repository-local worktree filter would make its operation unsafe; use Git in a terminal for those repositories.

After fetching, **Preview cleanup** selects candidates merged into the chosen base whose previously tracked origin branch disappeared. Select the branches and explicitly confirm. The app checks the preview again and excludes branches checked out in a worktree. Do not run concurrent Git mutations in another app while using these actions.

**Manage branches** creates, renames, or safely deletes a branch locally or on the configured origin. Origin rename requires atomic push support; protected branches may reject changes. Network actions are explicit, and the app sends no telemetry.

## Screenshot

![Git Graph showing commit details and changed files expanded below the selected row](docs/demo/desktop-preview.webp)

## Development

[Build from source and run tests](docs/development.md) · [Performance report](docs/performance.md)

[Desktop design](docs/superpowers/specs/2026-12-17-desktop-design.md) · [UI reference](https://github.com/mhutchie/vscode-git-graph)
