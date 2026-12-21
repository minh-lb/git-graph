# Git Graph development

To install Git Graph without building it, use the [prebuilt installers](../README.md#install).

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

See the [performance report](performance.md) for measurements and reproduction commands. The Rust suite runs real Git repositories. The browser suite tests the desktop UI against a synthetic IPC fixture; it is not a native installer test. The packaging workflow builds DEB and DMG for both x86-64 and ARM64.



## Native workflow walkthrough

The optional Linux walkthrough uses the actual desktop executable, a disposable repository with 512 commits, and a bare test origin. It does not access your Git hosting account.

```sh
cargo build --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol
cargo install tauri-driver --locked
scripts/demo-linux.sh src-tauri/target/debug/git-graph-desktop /tmp/git-graph-demo.mp4
```

Install WebKitWebDriver, Xvfb, xauth, xdotool, FFmpeg, and DejaVu Sans on the Linux test machine. Native CI validates the walkthrough; only the explicitly enabled merged-build handoff produces an encrypted artifact.

## GPUI migration build

The separate Rust desktop target is for migration testing. It does not replace the released installer until the Git workflows and native packages reach parity.

After installing Rust stable and the native libraries listed in `.github/workflows/verify-gpui.yml`, run:

```sh
cargo run --locked --manifest-path desktop-gpui/Cargo.toml
```

Use **Open Repository…** with a disposable Git checkout. This build covers native folder selection, virtualized history, branch scope, commit/file preview, branch comparison, and review of uncommitted changes. To compare two loaded branches, select **Compare branches**, then choose the base and target in the sidebar. Stage or unstage a whole file, or select added/removed diff lines and apply only those lines when the patch supports it. The Working Changes message field commits only what is already staged. Drafts are stored locally per worktree, survive app restarts, and are cleared after a successful commit. The GPUI app imports the old Tauri Recent list and pins once without changing that list. It does not import commit-message drafts from Tauri's webview. Before replacing an older copy, open each worktree with a pending draft in Tauri, copy its message from Working Changes, then paste it into the same worktree in GPUI to let autosave store it. Do not commit or discard an old draft just to transfer it. The existing installer remains the supported way to use the full application.

**Sync status** shows the checked-out branch, upstream, and ahead/behind counts from cached refs. **Fetch origin** is explicit. Pull is fast-forward only, and Push never force-pushes. After fetching, preview local cleanup against the checked-out base branch, select eligible branches, then review and confirm deletion. The app refuses candidates whose tips changed since preview.

To create a local or origin branch, open a commit and choose the corresponding **New branch** action. To rename or delete an origin branch, select it in the sidebar, then choose **Manage selected branch**. Both actions require confirmation and refuse a branch that moved since the displayed snapshot. Individual local rename and delete are not available in GPUI. Branch actions do not check out the new branch.

### GPUI native startup smoke on Linux

After building the GPUI executable, run this in a Linux graphical test environment:

```sh
xvfb-run -a -s '-screen 0 1366x900x24 -nolisten tcp' \
  bash scripts/smoke-gpui-linux.sh desktop-gpui/target/debug/git-graph-gpui gpui-smoke.png
```

Install Python 3, Xvfb, xauth, xdotool, ImageMagick, and Mesa's Vulkan driver. The smoke starts the real executable with a temporary Git repository and captures its native X11 window. It checks the loaded repository title and a non-blank image, not individual controls, picker behavior, or performance. Ubuntu matrix jobs verify the saved light and dark palettes and save both screenshots; the macOS jobs currently build and run Rust tests only.

### Recent repositories in the GPUI build

The start screen lists recently opened repositories. Pin a repository to keep it above the recent entries, use **Recent** to switch from the graph, or **Forget** to remove a shortcut without touching the checkout. The app does not open a repository automatically at startup. When a saved repository is opened, it restores the branch filter and Include origin setting if the same worktree still exists. A missing checkout stays in the list so it can be reopened if its drive is reconnected, or removed explicitly. GPUI's list is local and separate from the existing Tauri list.

Switch between light and dark using the sun/moon icon. The branch sidebar can be hidden from the toolbar, and each Local, Origin, and Tags group can collapse independently without changing the active branch filter. These preferences persist on the device.

### Search branches and tags in GPUI

Use **Find branch/tag** in the sidebar to filter the loaded Local, Origin
and Tags lists without changing the graph. This search does not fetch. Press
Enter when exactly one branch matches to select it; tags are listed without
changing graph scope. Escape clears the filter and restores the collapsed groups.

### GPUI installer candidates

The **Package GPUI candidates** pull-request workflow builds independent
Ubuntu 22.04 (amd64/arm64) and macOS 15 (Intel/Apple Silicon) installers.
The Ubuntu build runner matches the existing Tauri package floor; the
separate benchmark still runs on Ubuntu 24.04 with the identical amd64
package. A passing benchmark does not qualify the older runtime; its own
install-and-render check must also pass.
It does not publish a release or replace the Tauri installers. A successful
Ubuntu job installs the package, opens a disposable repository under Xvfb,
and exercises commit search, branch filtering, diff modes, staging an
individual line, and committing without including the unstaged edit.
A separate Wayland check uses a private Weston compositor and verifies
the history renders without X11 available to the app. Both checks use
software-rendered virtual displays, not desktop hardware.
A successful macOS job copies the app from the mounted DMG, verifies its
architecture and signature, and checks that it opens a visible window
and restores repository scope after restart. It also verifies the
fallback when a cached remote ref disappears. The macOS test does not
simulate mouse or keyboard input or measure rendering latency.

To build a candidate locally on one of these platforms, with its GPUI build
dependencies installed:

```sh
cargo build --release --locked --manifest-path desktop-gpui/Cargo.toml
bash scripts/package-gpui.sh desktop-gpui/target/release/git-graph-gpui gpui-candidates
```

On Ubuntu packaging also needs `dpkg-dev`. The macOS candidate is ad-hoc
signed, not notarized; it is intended for development validation, not as a
Gatekeeper-ready distribution.

The GPUI toolbar's flag opens the English / Tiếng Việt menu. The choice is
stored locally and applies to the main controls, branch tools, Working
Changes, search and diff. Repository data and raw Git diagnostics are not
translated; some detailed status messages still use English.
