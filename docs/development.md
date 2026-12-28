# Git Graph development

The default app is native Rust and GPUI Kit 1.0.0, with the shared Git core in the root crate. No Node.js, Tauri or WebView build is needed. Install Git 2.43+ and current stable Rust. The supported package floors are Ubuntu 22.04+ and macOS 15+.

## Build and verify

Ubuntu prerequisites:

```sh
sudo apt update
sudo apt install build-essential git dpkg-dev libasound2-dev libfontconfig1-dev libfreetype6-dev libssl-dev libvulkan-dev libwayland-dev libx11-dev libxcb-render-util0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev libdbus-1-dev
```

macOS: `xcode-select --install`. Then on either platform:

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --manifest-path desktop-gpui/Cargo.toml
cargo fmt --manifest-path desktop-gpui/Cargo.toml --all -- --check
python3 scripts/test-gpui-notices.py
# Python 3.11+ for the version test
python3 scripts/test-release-version.py
```

After installing Rust stable and the native libraries listed in `.github/workflows/verify-gpui.yml`, run:

```sh
cargo run --locked --manifest-path desktop-gpui/Cargo.toml
```

Use **Open Repository…** with a disposable Git checkout. This build covers native folder selection, virtualized history, branch scope, commit/file preview, branch comparison, and review of uncommitted changes. To compare two loaded branches, select **Compare branches**, then choose the base and target in the sidebar. Stage or unstage a whole file, or select added/removed diff lines and apply only those lines when the patch supports it. The Working Changes message field commits only what is already staged. Drafts are stored locally per worktree, survive app restarts, and are cleared after a successful commit. The GPUI app imports the old Tauri Recent list and pins once without changing that list. It does not import commit-message drafts from Tauri's webview. Before replacing an older copy, open each worktree with a pending draft in Tauri, copy its message from Working Changes, then paste it into the same worktree in GPUI to let autosave store it. Do not commit or discard an old draft just to transfer it. The published v0.4.0 installer is the previous Tauri version. The native source on main is the upcoming 0.5.0.

**Sync status** shows the checked-out branch, upstream, and ahead/behind counts from cached refs. **Fetch origin** is explicit. Pull is fast-forward only, and Push never force-pushes. After fetching, preview local cleanup against the checked-out base branch, select eligible branches, then review and confirm deletion. The app refuses candidates whose tips changed since preview.

To create a local or origin branch, open a commit and choose the corresponding **New branch** action. To rename or delete an origin branch, select it in the sidebar, then choose **Manage selected branch**. Both actions require confirmation and refuse a branch that moved since the displayed snapshot. Individual local rename and delete are not available in GPUI. Branch actions do not check out the new branch.

### Native startup smoke on Linux

After building the GPUI executable, run this in a Linux graphical test environment:

```sh
xvfb-run -a -s '-screen 0 1366x900x24 -nolisten tcp' \
  bash scripts/smoke-gpui-linux.sh desktop-gpui/target/debug/git-graph-gpui gpui-smoke.png
```

Install Python 3, Xvfb, xauth, xdotool, ImageMagick, and Mesa's Vulkan driver. The smoke starts the real executable with a temporary Git repository and captures its native X11 window. With `light review`, it exercises commit search, diff modes, hunk and line selection, staged-only commit, and sidebar resizing. The default launch journey verifies the native window. Ubuntu matrix jobs verify the saved light and dark palettes and save both screenshots; the macOS jobs currently build and run Rust tests only.

### Recent repositories

The start screen lists recently opened repositories. Pin a repository to keep it above the recent entries, use **Recent** to switch from the graph, or **Forget** to remove a shortcut without touching the checkout. The app does not open a repository automatically at startup. When a saved repository is opened, it restores the branch filter and Include origin setting if the same worktree still exists. A missing checkout stays in the list so it can be reopened if its drive is reconnected, or removed explicitly. The app stores native preferences locally per worktree and does not change the old Tauri list.

Switch between light and dark using the sun/moon icon. The branch sidebar can be hidden from the toolbar, and each Local, Origin, and Tags group can collapse independently without changing the active branch filter. Sidebar width, visibility, and group collapse persist separately for each validated worktree. Theme and language are device-level.

### Search branches and tags

Use **Find branch/tag** in the sidebar to filter the loaded Local, Origin
and Tags lists without changing the graph. This search does not fetch. Press
Enter when exactly one branch matches to select it; tags are listed without
changing graph scope. Escape clears the filter and restores the collapsed groups.

### Native installer verification

The **Package native Git Graph** pull-request workflow builds independent
Ubuntu 22.04 (amd64/arm64) and macOS 15 (Intel/Apple Silicon) installers.
The Ubuntu build runner matches the existing Tauri package floor; the
separate benchmark runs on Ubuntu 24.04 against the previous Tauri installer. A passing benchmark does not qualify the older runtime; its own
install-and-render check must also pass.
Pull-request and main-push candidate jobs do not publish an installer. An explicit valid version tag invokes the native package workflow through the release workflow. The reviewed one-time v0.5.0 marker is the sole main-push release exception. A successful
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
