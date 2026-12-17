# git-graph

A native Rust command-line Git history explorer for macOS and Ubuntu. Interactive terminal graph, commit details, file diffs, branch navigation, search and filters. Read-only and offline.

**Status:** Foundation in progress. CLI flags, `--help`, and `--version` are available. Repository history and the interactive view are not implemented yet.

```sh
git-graph
git-graph --all
git-graph --branch main
git-graph --plain --limit 500
```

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
