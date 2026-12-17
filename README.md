# git-graph

A read-only Rust CLI for exploring Git history in a terminal. Use the interactive graph to browse branches and commits, or plain output for scripts and pipes.

**Version:** 0.1.0 acceptance candidate. [Acceptance report](docs/release-acceptance.md) · [Compatibility](docs/compatibility.md)

## Installation

Build from this repository with **Git 2.43+** and **Rust 1.85+**. Native CI has tested Ubuntu 22.04 and macOS 15 on x86-64 and ARM64; macOS 13 and 14 were not tested natively.

### Ubuntu

```sh
sudo apt update
sudo apt install build-essential curl git
git --version
```

If Git is older than 2.43, use the Git Maintainers PPA from [Git’s Ubuntu instructions](https://git-scm.com/install/linux):

```sh
sudo apt install software-properties-common
sudo add-apt-repository ppa:git-core/ppa
sudo apt update
sudo apt install git
git --version
```

### macOS

Install the [Xcode Command Line Tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools) if needed:

```sh
xcode-select --install
git --version
```

If Apple’s Git is older than 2.43 and you use Homebrew, run `brew install git` and check `command -v git` and `git --version` in a new terminal.

### Build and run on either platform

Install the stable toolchain through [rustup](https://rustup.rs/) if `rustc --version` reports a version below 1.85 or Rust is not installed. Open a new terminal after installation.

```sh
git clone https://github.com/minh-lb/git-graph.git
cd git-graph
cargo build --locked --release
./target/release/git-graph --version
./target/release/git-graph --path "/path/to/your/git-repo"
```

For a user-local installation without changing your `PATH`:

```sh
cargo install --path . --locked --root "$HOME/.local/opt/minh-git-graph"
"$HOME/.local/opt/minh-git-graph/bin/git-graph" --path "/path/to/your/git-repo"
```

Use the explicit binary path. `brew install git-graph` and `cargo install git-graph` install programs from other projects. See [install, uninstall and archive verification](docs/install.md).

## Use the graph

The history table separates lanes, commit messages, and metadata. Wider terminals also show a selected-commit inspector. Use a terminal of at least **60×15** cells.

| Key | Action |
| --- | --- |
| `↑` / `↓` or `j` / `k` | Select a commit |
| `←` / `→` | Pan the graph |
| `Enter` | Open commit details |
| `d`, then `Enter` | Show changed files and open the selected file diff |
| `b` | Switch scope or branch |
| `/`, then `n` / `N` | Search, then move to the next or previous match |
| `f` | Filter by author and date |
| `r` / `?` / `q` | Reload / help / go back or quit |

```sh
# See all refs
./target/release/git-graph --all --path "/path/to/your/git-repo"

# Save up to 100 commits from the selected branch as plain text
./target/release/git-graph --branch main --limit 100 --plain --ascii --no-color \
  --path "/path/to/your/git-repo" > history.txt
```

## Video guide

[![Watch the git-graph tutorial](docs/demo/git-graph-ui.png)](docs/demo/git-graph-guide.mp4?raw=true)

[Watch or download the MP4](docs/demo/git-graph-guide.mp4?raw=true). The video shows installation on Ubuntu and macOS, then uses the real CLI to inspect a merge, open a file diff, search commits and switch branches.

[Terminal recording](docs/demo/acceptance-ui.cast) · [UI reference: VS Code Git Graph](https://github.com/mhutchie/vscode-git-graph)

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

Start with the requirements and architecture, then use the specifications and test plan for implementation details.

## Scope

MVP does not mutate Git repositories, fetch remote data or require a network service. Partial/promisor repositories are unsupported. Automatic refresh, Git write commands and public package distribution are deferred.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
python3 tests/pty/terminal.py ./target/release/git-graph
```
