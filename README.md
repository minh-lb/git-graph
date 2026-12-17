# Git Graph

A desktop app for exploring Git history and managing branches on **macOS and Ubuntu**. See commit ancestry, branch and tag labels, changed files and diffs in one window. Git Graph opens from the desktop launcher; there is no command-line interface.

## Install

**Use a prebuilt installer from GitHub Releases.** No cloning, Rust, or Node.js needed.

| System | Download v0.2.0 |
| --- | --- |
| Ubuntu x86-64 (`amd64`) | [Download .deb](https://github.com/minh-lb/git-graph/releases/download/v0.2.0/git-graph-0.2.0-ubuntu-amd64.deb) |
| Ubuntu ARM64 (`arm64`) | [Download .deb](https://github.com/minh-lb/git-graph/releases/download/v0.2.0/git-graph-0.2.0-ubuntu-arm64.deb) |
| Mac with Apple silicon (M-series) | [Download .dmg](https://github.com/minh-lb/git-graph/releases/download/v0.2.0/git-graph-0.2.0-macos-apple-silicon.dmg) |
| Mac with an Intel processor | [Download .dmg](https://github.com/minh-lb/git-graph/releases/download/v0.2.0/git-graph-0.2.0-macos-intel.dmg) |

For other versions, open [GitHub Releases](https://github.com/minh-lb/git-graph/releases) and choose the installer under **Assets**, not **Source code**. The v0.2.0 packages predate the branch management changes on `main`.

### Ubuntu

1. If you're unsure which DEB to download, run `dpkg --print-architecture`.
2. Open the DEB with your package installer. If no installer opens, run the corresponding command from the folder where you downloaded it:

   ```sh
   # x86-64
   sudo apt install ./git-graph-0.2.0-ubuntu-amd64.deb
   # ARM64
   sudo apt install ./git-graph-0.2.0-ubuntu-arm64.deb
   ```

3. Open **Git Graph** from Applications.

### macOS

1. If you're unsure which DMG to download, open **Apple menu → About This Mac**. **Chip** means Apple silicon; **Processor** with Intel means Intel.
2. Open the DMG, drag **Git Graph** to **Applications**, and open it from Finder.

The macOS preview is ad-hoc signed and not notarized. Gatekeeper may block it; see [Apple's guidance](https://support.apple.com/en-us/102445).

### Before opening a repository

Run `git --version`. Git Graph needs **Git 2.43 or newer**. On Ubuntu, use [Git's installation guide](https://git-scm.com/install/linux) if the default package is too old. On Mac, try [Xcode Command Line Tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools). If that Git is too old and you use Homebrew, run `brew install git`; Git Graph can find Git in the standard Homebrew locations.

For download verification, use [SHA256SUMS.txt](https://github.com/minh-lb/git-graph/releases/download/v0.2.0/SHA256SUMS.txt).

## Use

1. Click **Open repository…** and choose a local Git folder. Toggle **Branches** or **Details** in the title bar when you want more room for history.
2. The **Graph branch** dropdown defaults to **All branches**. Select a branch to show its reachable history or select **Current HEAD**. Turn on **Include origin** to add cached `origin/*` refs without fetching. Tags jump to their target if it is already loaded.
3. Click a commit to see its parents, message and changed files. Click a file to see its diff. Merge diffs compare with the first parent.
4. Choose **Dark** or **Light** in the title bar. Git Graph remembers the choice on this device.
5. Search by hash, message, author or ref. Use **Filters** for author/date. Matches are highlighted without hiding graph rows. Click **Reload** after changes to the repository.

The app reads up to 500 commits per view. Browsing history, filters, and Reload do not change a repository or contact a remote. Partial/promisor repositories are not supported. The app sends no telemetry.

### Manage branches

Open **Manage branches** and choose **Local** or **origin**. You can create a branch from the selected commit, rename it, or delete it. Local delete uses Git's safe deletion checks; the app does not force-delete an unmerged or checked-out branch. A deletion or an origin rename requires separate confirmation.

Only explicit changes to **origin** contact the configured remote. They use your existing non-interactive Git authentication. Remote rename requires atomic push support, and protected branches may reject changes. If your cached origin list is stale, fetch it with Git outside the app and then click **Reload**.

## Screenshot

![Git Graph compact desktop layout with commit history and a file diff](docs/demo/desktop-preview.webp)

## Development

[Build from source and run tests](docs/development.md) · [Performance report](docs/performance.md)

[Desktop design](docs/superpowers/specs/2026-12-17-desktop-design.md) · [UI reference](https://github.com/mhutchie/vscode-git-graph)
