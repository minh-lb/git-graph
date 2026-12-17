# Git Graph desktop

Replace the terminal product with a standalone, local, read-only desktop app for Ubuntu and macOS. Reuse the Rust Git adapter and graph geometry; remove command parsing, plain output, terminal UI/dependencies/tests and terminal-specific release materials. The existing Git executable remains an internal dependency, not a command users must invoke.

## User flow

Open Git Graph from the app launcher and select a local folder. The sidebar selects HEAD, all refs or a branch, and lists tags for navigation. The history shows colored lanes, commit messages, references, authors, dates and IDs. Selecting a commit opens its metadata and changed files; selecting a file shows the unified diff. Search and author/date filters dim unrelated commits without breaking ancestry. Reload is manual.

## Approaches

Tauri 2 keeps integration in Rust and uses the platform WebView for the graph and split panes. A pure Rust widget toolkit would require more custom UI and packaging work. Electron would add a JS runtime and a second process boundary to call the existing Rust core. Use Tauri and the existing Git tools rather than introducing a second Git implementation.

## Boundaries and acceptance

No Git write operations, remote fetch, login, server, or telemetry. A native picker supplies the repository; UI calls select only refs, commits and files from the loaded snapshot. Render Git strings as text. Test invalid folders, empty repos, branches, merges, rename diffs, literal search and stale selections. Package Ubuntu as DEB and macOS as DMG. Distinguish local/CI evidence and unsigned development DMGs from a notarized public release.
