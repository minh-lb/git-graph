# Desktop performance

The Tauri/WebView measurements below are historical. To reproduce the retired browser tests, check out tag `v0.4.0`; the native main no longer contains that test harness. See [GPUI Kit benchmark evidence](gpui-kit-experiment.md) for the later native comparison.

Measured on December 17, 2026 on a Debian 13 x86-64 cloud machine (Git 2.56.1, stable Rust 1.100.1 and Chromium 156). These are local measurements, not release thresholds.

## History density and UI

The 1280 × 800 viewport shows **24 complete commit rows instead of 16** with both side panels open, an increase of 50%. Ordinary commit rows are 26 px rather than 34 px. The fixture has 500 linear commits and 24 reference labels; a history with more merge connectors may show fewer commit rows.

30 samples per UI operation, after three warm-ups. Both layouts use the same fixture and browser. Baseline and final runs were taken separately on a shared host; their latency difference does not establish a regression or speedup. Timing through paint includes two animation-frame callbacks, so it varies with scheduling. The interface uses synthetic IPC responses; these numbers do not include Git subprocesses, native WebKit or cold application startup.

| UI operation | Before p50 / p95 | Compact p50 / p95 |
| --- | ---: | ---: |
| Reload and render 500 rows through paint | 106.5 / 154.5 ms | 123.0 / 188.4 ms |
| Search 500 rows through paint | 76.0 / 105.2 ms | 83.0 / 183.6 ms |
| Search handler alone | 1.9 / 5.9 ms | 2.3 / 5.6 ms |

## Real Git and Rust

30 samples per operation, after warming up. The optimized Rust test generates a local Git repository with 2,500 commits and recurring multi-parent merges. It reads and routes the newest 500 commits. The measured diff is one changed text file.

| Rust operation | p50 | p95 |
| --- | ---: | ---: |
| Open history and construct graph | 165.1 ms | 447.7 ms |
| Read commit details and changed files | 126.5 ms | 315.0 ms |
| Read selected file diff | 129.1 ms | 203.4 ms |

The subsystems were measured separately. These results should not be added together to claim an end-to-end time. Native packaging and window smoke tests do not measure macOS GUI latency.

## Many branches

The real-Git case uses **65 local branches** (main plus 64 parallel topics with eight commits each). A merge retains all topic tips and produces **65 graph lanes**, 500 loaded commits and 627 graph rows. Switching to one topic is checked against its exact tip and all nine reachable commits. The browser case supplies 65 refs, 64 concurrent lanes and 500 commits. It verifies horizontal scrolling, opening the last branch and returning to the full graph. Both measure 30 samples after warm-up.

| Operation | p50 | p95 |
| --- | ---: | ---: |
| Real Git: load and route the wide graph | 138.5 ms | 259.9 ms |
| Real Git: switch to one branch | 132.0 ms | 208.2 ms |
| Chromium: switch back to the wide graph through paint | 351.0 ms | 492.7 ms |
| Chromium: switch to one branch through paint | 49.1 ms | 69.2 ms |
| Chromium: search the wide graph through paint | 108.9 ms | 244.6 ms |

The wide browser fixture deliberately keeps dozens of lanes active across the entire table. With an opening merge that wide, the compact connector rows leave room for nine complete commits. The test confirms that all 65 local branches appear in the dropdown. The heavier render here is a stress case, not a claim about all repositories with 65 branch names.

## Reproduce

```sh
cargo test --release --locked --test desktop_performance -- --ignored --nocapture --test-threads=1
npm ci --ignore-scripts
npx playwright install chromium --only-shell
npm run test:perf
```

To compare another revision, set `GIT_GRAPH_UI_DIR` to the absolute path to its `ui/` folder before running the same browser test.


## Batched graph strokes

The graph keeps a path per visual style within each row instead of creating an element for every segment. On the synthetic 500-commit/65-branch fixture, wide graph edge paths dropped from **36,159 to 3,431** (about 90.5% fewer); the linear fixture stayed at 501. Two shared-host Chromium runs showed lower wide-render latency after batching, but the absolute p95 varied with CPU load and was not consistently below 300 ms. The node count is the reproducible structural gain; these numbers are not a native-app latency guarantee.

## Comparing native Tauri and GPUI repo opening

The historical GPUI candidate workflow benchmarked the optimized Ubuntu amd64 candidate
against the published Tauri v0.4.0 installer (checksum pinned in CI). It seeds
both Recent lists in disposable profiles with the same 514-commit repository,
65 branch tips and a 500-commit initial history limit. Both apps open an
identically sized native X11 window under Xvfb with software rendering.

One unmeasured warm-up per app identifies the visible top commit. The timed
boundary is sending the click on the recent repository through the first
matching captured pixels of that commit's subject. It includes input
dispatch, Git, graph layout and presentation, but excludes process startup,
picker interaction and OCR. The harness alternates app order and reports raw
samples, p50, p95 and the capture interval around each hit. Artifacts include
calibration screenshots to check that each marker actually represents the
same top commit.

This is a warm-filesystem synthetic opening benchmark on one Linux
architecture. It does not measure scroll, diff latency, GPU hardware,
macOS, or which layer caused a difference. Treat differences within the
observed capture interval as unresolved; a shared-runner result is not a
release threshold.

### First native opening result

Ubuntu 24.04 amd64, Xvfb/software graphics, 10 alternating timed trials
after one warm-up per app. Git Graph v0.4.0 (Tauri) versus GPUI draft
`c286de1`:

| Package | p50 | p95 | Median capture gap |
| --- | ---: | ---: | ---: |
| Tauri v0.4.0 | 1,050.2 ms | 1,112.1 ms | 36.7 ms |
| GPUI draft | 169.0 ms | 186.6 ms | 23.0 ms |

[Raw samples and calibrated frames](https://github.com/minh-lb/git-graph/actions/runs/50542446494/artifacts/17331913198).
Both screenshots show the unique “Wide History Ready” subject. This measures
opening this fixture, not scrolling, diff latency, or macOS performance.
