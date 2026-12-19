# Native GPUI desktop
Replace the webview with a native Rust interface for Ubuntu and macOS. GPUI is the chosen UI; the existing Rust Git engine and its subprocess isolation, checkout identity and validated operations stay in place.

Use an isolated GPUI binary until feature and installer parity. Switching the default immediately would remove working features; embedding the existing web UI would keep the dependency the migration is intended to remove.

- Match current repository selection and recent/pinned state, history and branch filters, inline commit details, file diff, working changes, comparisons, sync and branch operations.
- Compute Git operations off the UI thread. Suppress stale results across repository, history or selection changes. Reuse the existing Git safety adapters rather than accepting raw UI-provided refs, filenames or commands.
- Keep a virtualized timeline and paint graph lanes using GPUI. Performance claims require a same-machine baseline, including 500 commits/65 branches.
- Only remove Tauri/JS from production packaging when the GPUI app passes native walkthroughs, builds both Ubuntu and macOS architectures, and preserves the documented interaction and safety guarantees. Keep v0.4.0 intact.
