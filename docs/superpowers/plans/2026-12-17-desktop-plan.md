# Git Graph Desktop Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans and verify each task before proceeding.

**Goal:** Replace the terminal companion with a desktop Git history explorer.
**Architecture:** Keep the read-only core as a Rust library. Add typed snapshots, Tauri commands and a static UI using SVG for the existing graph geometry.
**Tech stack:** Rust, Tauri 2, JavaScript, CSS, SVG.
**Spec:** `docs/superpowers/specs/2026-12-17-desktop-design.md`.

1. In `tests/explorer.rs`, exercise a synthetic repository, branch scope, merge graph, literal file diff and missing selections; run red. Implement the desktop adapter in `src/explorer.rs` and retain the core Git/graph tests. Remove terminal-only modules and dependencies. Run format, lint and tests.
2. In `ui/`, use a sidebar, scrollable graph, search/filter tools and commit inspector. Test invalid ranges, matching and graph protocol; verify IPC command use and stale asynchronous results in Chromium with a synthetic fixture. Connect Tauri in `src-tauri/` to the native picker and core adapter.
3. Update the Ubuntu/macOS build matrix and README; build DEB/DMG and verify native launch where possible. Record the usage flow and inspect frames. Review the exact diff and keep main unchanged while any required check is missing.
