# Changelog

## 0.5.0 (unreleased)

- Replace the Tauri/WebView application and Node.js build with native Rust and GPUI Kit; retain the shared Git engine, desktop launcher, package identity and existing release history.
- Restore repository-specific sidebar preferences, author/date commit filters, full commit metadata/copy hash, branch labels, rounded graph bends, keyboard history navigation, and hunk selection in addition to file/line staging.
- Use native installer CI for Ubuntu 22.04+ and macOS 15+ on both architectures; tag-driven publication verifies strict notices, upgrade smoke and uploaded checksums before making a preview public.
- Keep local branch creation and reviewed cleanup; individual rename/delete operate only on origin. Old recent/pinned shortcuts import once; copy pending v0.4.0 WebView drafts manually before upgrading.

## 0.4.0

- Expand commit details inline and open changed-file diffs in a dialog.
- Open Working Changes above commit history to inspect, stage, and commit local edits.
- Switch between English and Vietnamese or light and dark mode from the toolbar.
- Resize or collapse the branch sidebar; collapse local branches, origin branches, and tags independently.
- Use a compact Include origin switch (cached refs only) and rounded graph connectors.

## 0.3.0

- Restore recent repositories, branch scope, selection, and layout on reopen.
- Compare branches, load older commits, and switch between unified and side-by-side diffs.
- Stage or unstage files, hunks, or lines; keep commit drafts per worktree and open conflicted text in an editor.
- Fetch, fast-forward pull, push, and preview cleanup of merged local branches whose upstreams are gone.
- Compact history and faster rendering for wide commit graphs.


- Compact history and optional sidebar/inspector; add performance checks for large history and many branches.
- Select a graph branch or view all local branches, with optional cached origin refs.
- Create, rename and delete branches locally or on origin with explicit confirmation for destructive actions.

## 0.2.0

Git Graph is now a desktop application for Ubuntu and macOS. It opens repositories through a native folder picker and shows the graph, refs, commit metadata, changed files and diffs. The former terminal interface and command-line flags are removed.
