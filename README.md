# Git Graph

A read-only desktop app for exploring local Git repositories on **macOS and Ubuntu**. See commit ancestry, branch and tag labels, changed files and diffs in one window. Git Graph opens from the desktop launcher; there is no command-line interface.

## Install

Download the DEB or DMG for your CPU from [GitHub Releases](https://github.com/minh-lb/git-graph/releases). You do not need Rust or Node.js to install it.

Install **Git 2.43+** first. The app reads local repositories using Git on your machine.

- **Ubuntu:** Open a DEB built for your architecture with the software installer, or run `sudo apt install ./<downloaded-package>.deb`. Then find **Git Graph** in Applications. Ubuntu 22.04 may require a newer Git from the [Git Maintainers PPA](https://git-scm.com/install/linux).
- **macOS:** Open a DMG for Apple Silicon or Intel, drag **Git Graph** to Applications and open it from Finder. Install Git with [Xcode Command Line Tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) or Homebrew if the system Git is too old. The app detects the standard Homebrew locations even when launched from Finder.

The macOS preview is ad-hoc signed (no Apple Developer ID) and not notarized. Gatekeeper may block it. See [Apple's guidance](https://support.apple.com/en-us/102445). Each release includes `SHA256SUMS.txt`.

## Use

1. Click **Open repository…** and choose a local Git folder.
2. Pick **All references**, **Current HEAD**, or a branch in the sidebar. Tags jump to their target if it is in the loaded history.
3. Click a commit to see its parents, message and changed files. Click a file to see its diff. Merge diffs compare with the first parent.
4. Choose **Dark** or **Light** in the title bar. Git Graph remembers the choice on this device.
5. Search by hash, message, author or ref. Use **Filters** for author/date. Matches are highlighted without hiding graph rows. Click **Reload** after changes to the repository.

The app reads up to 500 commits per view. It does not modify repositories, access remotes, or send telemetry. Partial/promisor repositories are not supported.

## Video guide

[![Git Graph desktop preview](docs/demo/desktop-preview.webp)](docs/demo/desktop-walkthrough.mp4?raw=true)

[Watch or download the walkthrough](docs/demo/desktop-walkthrough.mp4?raw=true). It shows the history graph, a merge diff, search and branch navigation. The clip uses a synthetic repository in the UI test, not a native installation.

## Build from source

Install current stable [Rust](https://rustup.rs/), Node.js 22 or newer and the [Tauri desktop prerequisites](https://v2.tauri.app/start/prerequisites/).

**Ubuntu**
```sh
sudo apt update
sudo apt install build-essential git libwebkit2gtk-4.1-dev libgtk-3-dev \
  libxdo-dev libayatana-appindicator3-dev librsvg2-dev
```

**macOS**
```sh
xcode-select --install
```

**Either platform**
```sh
git clone https://github.com/minh-lb/git-graph.git
cd git-graph
npm ci --ignore-scripts
npm run desktop -- dev
```

Build an installer on the target OS:

```sh
# Ubuntu
npm run desktop -- build --ci --bundles deb -- --locked
# macOS
npm run desktop -- build --ci --bundles dmg -- --locked
```

Installers are written to `src-tauri/target/release/bundle/`.

## Verify

```sh
cargo test --locked --all-targets
npm test
npx playwright install chromium --only-shell
npm run test:browser
```

The Rust suite runs real Git repositories. The browser suite tests the desktop UI against a synthetic IPC fixture; it is not a native installer test. The packaging workflow builds DEB and DMG for both x86-64 and ARM64.

[Desktop design](docs/superpowers/specs/2026-12-17-desktop-design.md) · [UI reference](https://github.com/mhutchie/vscode-git-graph)
