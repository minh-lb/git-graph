# GPUI Kit cutover

User approved replacing the Tauri app after the isolated GPUI Kit trial and merging only after review/tests pass. Keep the Rust Git core and native package identities; v0.4.0 remains the previous Tauri release. Main becomes native GPUI Kit 1.0.0 with official GPUI 0.3.0, and the next version is 0.5.0. Do not tag or publish this change.

## Requirements

- Remove the retired WebView implementation, Node toolchain, Tauri-specific tests and workflows; preserve Git core, native smoke/upgrade tests, and historical benchmark data. Move icons to the native app.
- Preserve repository selection, history, branch/tag scope, origin switch, search, inline details, diff views, working changes, staging (file, hunk, line), draft safety, comparison, sync and reviewed branch mutations. Individual local rename/delete remain deliberately absent per prior user direction; cleanup and local creation remain. The diff uses the full application width. Preserve separate sidebar width/visibility/group state per repository and existing one-time recent-list migration, without writing or deleting old WebView state. Document manual transfer of old pending drafts before upgrading.
- Native Git operations retain their existing guarded snapshots and validation. Hunk selection toggles only selectable raw indices of the clicked hunk; binary/truncated/unsupported patches provide no partial selection.
- Default GitHub CI validates Rust core and native app; packaging verifies Ubuntu 22.04 amd64/arm64 and macOS 15 Intel/Apple Silicon upgrade from the checksum-pinned v0.4.0 package. Tags matching both Rust manifests trigger the GPUI package workflow then a four-asset preview release with SHA256, never from a main push. Keep strict dependency notices. Optional Developer ID notarization fails closed, only on main dispatch/tag release; no secrets supplied in PR. Keep v0.4.0 links explicit until a new release exists.
- Validate native actions in disposable repos; document macOS GUI input/performance limitations. Benchmark only measured evidence. Review full main-to-head diff; squash merge only when verified and no material defects, then check main CI.
