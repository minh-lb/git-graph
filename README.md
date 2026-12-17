# git-graph

A native Rust command-line Git history explorer for macOS and Ubuntu. Interactive terminal graph, commit details, file diffs, branch navigation, search and filters. Read-only and offline.

**Status:** Plain and interactive history views are available. In the interactive view, use the arrow keys or mouse to select commits, `Page Up`/`Page Down` to navigate, `r` to reload local history, and `q` to exit. Press `Enter` to view a commit’s full details and `Esc` to return to the graph. Press `b` to switch between HEAD, all refs, and a local or remote branch. Use `/` to search loaded commits, `n`/`N` to cycle matches, and `f` to filter by author or dates. Press `d` from the graph or commit details to open the changed-file list. Use `Enter` to view a patch and `Tab` to switch panes.

```sh
cargo build --locked --release
./target/release/git-graph --path /path/to/repository
./target/release/git-graph --all --ascii --path /path/to/repository
./target/release/git-graph --branch main --plain --limit 500 --path /path/to/repository
```

Use the explicit binary path to run this build. Other projects also distribute an executable named `git-graph`.

For private native archives and checksum validation, see the [installation guide](docs/install.md).

## Documentation

| Document | Purpose |
| --- | --- |
| [Requirements (SRS)](docs/requirements.md) | Product behavior and acceptance criteria |
| [Architecture](docs/design.md) | System design and technical decisions |
| [Technical specification](docs/technical-spec.md) | Git protocols, domain contracts, graph routing, state and safety |
| [TUI specification](docs/tui-spec.md) | Layout, views, keybindings and interaction rules |
| [Test plan](docs/test-plan.md) | Test cases, traceability and evidence |
| [Implementation plan](docs/implementation-plan.md) | Tasks, dependencies, milestones and definition of done |
| [Compatibility baseline](docs/compatibility.md) | Rust, Git, runner and dependency evidence |
| [Release plan](docs/release-plan.md) | Target matrix, packaging and release gates |

Start with requirements and architecture, then the detailed specifications. Implement in the order defined in the implementation plan. Runtime verification, dependency pinning and platform validation begin in Foundation.

## Scope

MVP does not mutate Git repositories, fetch remote data or require a network service. Partial/promisor repositories are unsupported. Automatic refresh, Git write commands and public package distribution are deferred.

## Development

Install stable Rust via rustup with `rustfmt` and `clippy`. This initial package uses Rust 2024 (Rust 1.85 or newer); see the compatibility baseline above for tested platforms and remaining gates.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
cargo run --locked -- --help
cargo run --locked -- --version
```
