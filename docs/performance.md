# Performance evidence (TC-32)

The 500-commit warm startup and 10,000-commit navigation budgets passed on the measured Linux host. These are measurements of one release build, not performance guarantees for other machines.

| Case | Samples | p50 | p95 | Target |
| --- | ---: | ---: | ---: | ---: |
| 500 linear commits, plain startup | 30 | 129.2 ms | 134.2 ms | ≤1 s |
| 500 linear commits, interactive startup | 30 | 153.8 ms | 156.7 ms | ≤1 s |
| 10,000 linear commits, interactive selection | 100 | 0.30 ms | 0.88 ms | ≤50 ms |

## Larger repositories

| Fixture | Plain time | Peak RSS |
| --- | ---: | ---: |
| 10,000 linear | 350 ms | 16.6 MiB |
| 10,000 merge-heavy | 380 ms | 16.6 MiB |
| 100,000 linear | 2.78 s | 83.6 MiB |
| 100,000 merge-heavy | 2.46 s | 94.2 MiB |
| 257 commits, 256 lanes | 128 ms | 30.1 MiB |

The 257-lane fixture returns an explicit resource-limit error. Larger fixtures above are one measured run each after local fixture construction, not p95 comparisons. The small plain samples can inherit a process high-water floor from the Python launcher under Linux; compare large RSS values within the same collection method, not small plain RSS with TUI /proc RSS.

## Reproduce

- Release binary from source `d616cc2725f274deea40f1f6d30b630177c0b516`; SHA-256 and all raw measurements are in [benchmark-samples.json](benchmark-samples.json).
- Linux x86_64, Intel Xeon Platinum 8573C, approximately 9.7 GiB visible memory, Git 2.56.1, Rust 1.85.0. No cold-cache trial.
- Fixtures are synthetic Git repositories. Startup measures spawn to full plain output or completion of the initial visible PTY frame, after five warm-up runs. Navigation measures input to the next selection marker in the loaded interactive graph. Local PTY dimensions are 120×40.

```sh
cargo build --locked --release
python3 scripts/benchmark.py ./target/release/git-graph \
  --source-sha "$(git rev-parse HEAD)" --output /tmp/git-graph-benchmark.json
```

Use `--quick` for a smoke check; its sample counts do not qualify as TC-32 evidence.
