# Desktop performance

Measured on December 17, 2026 on a Debian 13 x86-64 cloud machine (Git 2.56.1, stable Rust 1.100.1 and Chromium 156). These are local measurements, not release thresholds.

## History density and UI

The 1280 × 800 viewport shows **24 complete commit rows instead of 16** with both side panels open, an increase of 50%. Ordinary commit rows are 26 px rather than 34 px. The fixture has 500 linear commits and 24 reference labels; a history with more merge connectors may show fewer commit rows.

30 samples per UI operation, after three warm-ups. Both layouts use the same fixture and browser. Timing through paint includes two animation-frame callbacks, so it varies with scheduling. The interface uses synthetic IPC responses; these numbers do not include Git subprocesses, native WebKit or cold application startup.

| UI operation | Before p50 / p95 | Compact p50 / p95 |
| --- | ---: | ---: |
| Reload and render 500 rows through paint | 106.5 / 154.5 ms | 92.0 / 121.9 ms |
| Search 500 rows through paint | 76.0 / 105.2 ms | 68.5 / 105.0 ms |
| Search handler alone | 1.9 / 5.9 ms | 1.7 / 3.9 ms |

## Real Git and Rust

30 samples per operation, after warming up. The optimized Rust test generates a local Git repository with 2,500 commits and recurring multi-parent merges. It reads and routes the newest 500 commits. The measured diff is one changed text file.

| Rust operation | p50 | p95 |
| --- | ---: | ---: |
| Open history and construct graph | 141.6 ms | 177.4 ms |
| Read commit details and changed files | 122.7 ms | 131.7 ms |
| Read selected file diff | 125.4 ms | 139.8 ms |

The subsystems were measured separately. These results should not be added together to claim an end-to-end time. Native packaging and window smoke tests do not measure macOS GUI latency.

## Reproduce

```sh
cargo test --release --locked --test desktop_performance -- --ignored --nocapture
npm ci --ignore-scripts
npx playwright install chromium --only-shell
npm run test:perf
```

To compare another revision, set `GIT_GRAPH_UI_DIR` to the absolute path to its `ui/` folder before running the same browser test.
