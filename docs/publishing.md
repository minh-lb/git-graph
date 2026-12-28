# Publishing Git Graph

1. Update the version in root `Cargo.toml` and `desktop-gpui/Cargo.toml`, regenerate both Cargo locks, and merge the verified change into `main`.
2. From the intended merged commit, push a version tag (e.g. `git tag v0.5.0 && git push origin v0.5.0`). A normal main push does not publish anything. The one-time, reviewed `v0.5.0.publish` marker also triggers this specific release from main and creates its tag only after packaging succeeds; subsequent releases still require a version tag.
3. The [release workflow](../.github/workflows/release.yml) validates that the tag matches both Rust manifests and is an ancestor of main. It calls [native packaging](../.github/workflows/package-gpui.yml), which builds and checks all four Ubuntu/macOS installers, including the strict third-party notices and upgrade smoke. It refuses publication if any platform or optional signing check fails.
4. The workflow uploads all four validated installers and SHA256SUMS to a draft, re-downloads and verifies the bytes, then publishes the preview. Existing releases are not overwritten. Review a failed draft before retrying; never replace a release's assets silently.

Ubuntu 22.04+ and macOS 15+ (both Intel and Apple Silicon) are the supported floors. macOS is ad-hoc signed unless `MACOS_NOTARIZATION=true` is explicitly configured and the Developer ID signing path succeeds. See [signing](macos-signing.md).
