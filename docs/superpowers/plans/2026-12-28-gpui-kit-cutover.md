# GPUI Kit cutover implementation

1. Add failing regressions for per-repository sidebar persistence and hunk selection; implement minimally in native UI, extend the Linux native review journey. Use Kit switch for cached origin. Verify existing Git tests and native tests.
2. Remove obsolete Tauri/Node files, preserve icon assets and historical docs. Update versions and locked manifests. Update README, development/publishing/signing guides and changelog.
3. Promote the native package workflow to reusable tag release pipeline; keep strict notices, installation/upgrade smoke and separately guarded optional signing. Validate release version input and shell/YAML contracts. No tag or actual release.
4. Retarget PR #42 to main, verify exact head using CI (all four architectures), review/fix and squash merge if clear. Confirm main and post-merge CI; report remaining limitations, including real hardware benchmark and notarization credentials.
