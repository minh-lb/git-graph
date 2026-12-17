# Install a private acceptance build

Download the artifact for your OS and CPU architecture from the linked **Package native** run. Extract GitHub's ZIP, then work in the directory containing `SHA256SUMS` and the single `.tar.gz`.

| Native package job (check the linked run) | Artifact target |
| --- | --- |
| Ubuntu 22.04, x86_64 | `x86_64-unknown-linux-gnu` |
| Ubuntu 22.04, ARM64 | `aarch64-unknown-linux-gnu` |
| macOS 15, Intel | `x86_64-apple-darwin` |
| macOS 15, Apple Silicon | `aarch64-apple-darwin` |

Only use a target with a passing package job. Git 2.43+ is required. macOS 13/14 are not native acceptance targets; compiling with a deployment target does not establish compatibility.

Verify before extracting:

```sh
# macOS:
shasum -a 256 -c SHA256SUMS
# Ubuntu alternative:
sha256sum -c SHA256SUMS
```

If the checksum matches, extract to a fresh directory and invoke that exact binary:

```sh
install_dir="$(mktemp -d)"
tar -xzf "git-graph-v0.1.0-<TARGET>.tar.gz" -C "$install_dir"
"$install_dir/git-graph" --version
"$install_dir/git-graph" --path /path/to/repository
```

Substitute the archive filename for `git-graph-v0.1.0-<TARGET>.tar.gz` before running. Inspect `BUILD.json` for the exact source revision, platform, and hashes. To uninstall this executable, run `rm "$install_dir/git-graph"`; no application state is installed.

Do not use `brew install git-graph` or `cargo install git-graph` to install this project; those names resolve to another project. To build from this source, run `cargo build --locked --release` and invoke `./target/release/git-graph`, or use `cargo install --path . --locked --root "$install_dir"` and invoke `"$install_dir/bin/git-graph"`. No global PATH modification is necessary.

These are private, unsigned acceptance artifacts. There is no public release, license grant, signing or notarization claim, and no instruction to bypass platform safeguards.
