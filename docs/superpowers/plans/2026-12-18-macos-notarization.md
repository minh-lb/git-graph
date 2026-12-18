# macOS notarization implementation plan

**Goal:** Prepare an opt-in signed DMG pipeline without changing the existing preview downloads.

- Reuse the packaging matrix and Tauri bundler. Pass only named variables to the macOS signing step, only on main or a release tag as appropriate.
- Refuse missing or incorrect signing configuration before building. Require Developer ID signature, accepted Apple notary result and a validated DMG staple before the package job passes.
- Keep automatic releases ad-hoc by default. Verify normal packaging separately; exercise both signed targets from main before public release. No secrets or signed-run claims belong in this PR.
