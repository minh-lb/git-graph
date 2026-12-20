# Git Graph patch for gpui_platform_linux 0.3.0

Source: <https://crates.io/crates/gpui_platform_linux/0.3.0>, archive SHA-256
`661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51`.
Upstream license: Apache-2.0 (see LICENSE-APACHE).

Only `src/linux/x11/window.rs` differs from the shipped source. It prefers the
opaque X11 visual when client-side decorations are unavailable. This avoids
blank software Vulkan windows on Ubuntu 22.04 without changing the Wayland or
macOS backends. See [GPUI #192](https://github.com/zed-industries/gpui/issues/192)
and [the stock-Xvfb comparison](https://github.com/minh-lb/git-graph/actions/runs/50584308536).

Remove the Cargo patch and this directory once a pinned upstream release passes
the standard Ubuntu 22.04 package smoke without it. Do not regenerate it from an
unpinned archive. The Git Graph Cargo.lock remains the only build lockfile.
