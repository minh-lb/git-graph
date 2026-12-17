# Publishing Git Graph

1. Commit the same app version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, regenerate both Cargo locks and the npm lock if their manifests change, and merge into `main`.
2. From that merged commit, push a version tag, for example `git tag v0.2.1 && git push origin v0.2.1`.
3. The [release workflow](../.github/workflows/release.yml) rejects mismatched tags or commits outside `main`, builds and verifies all four DEB/DMG packages, and publishes them with SHA-256 checksums. It does not publish if a platform fails.

The initial v0.2.0 release is bootstrapped by the versioned notes file when these workflows first land on `main`. GitHub creates that first tag at publication. Later releases are triggered by pushed version tags, not by notes edits or ordinary pushes. Until Developer ID signing and notarization are configured, releases are marked as previews.
