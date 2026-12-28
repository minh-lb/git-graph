# GPUI migration plan
1. Add an isolated, pinned GPUI binary. Wire the existing Explorer to native open, graph, branch scope, commit details and file diff. Test a real temporary Git repo and filtered timeline identity.
2. Port the working tree, comparison and sync/branch interactions. Extract Tauri-independent state adapters without changing validation, leases, draft identity or confirmation requirements. Re-run the corresponding Rust integration tests and native journey.
3. Port persistent preferences, localization, keyboard access and recent repositories. Test round trips and compatibility with existing workspace data. Compare graph, scroll and diff performance with a 500-commit/65-branch fixture on both desktop platforms.
4. Build, launch and verify .deb and .dmg in the four-architecture CI matrix; update installation guidance and remove Tauri only at the final cutover. Do not publish a new release without a release request.
