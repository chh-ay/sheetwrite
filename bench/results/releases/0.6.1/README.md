# 0.6.1 baseline for the 0.7.0 release comparison

These results are the 0.6.1 side of `bench/results/release-comparison.json`. All of them were measured on the Linux benchmark machine (i9-12900H) with an 8 GiB memory cap per suite.

| Suites | Packages | Benchmark code | Recorded harness commit |
|---|---|---|---|
| data, core-paths, interaction, paged, chart-tracking, pivot | v0.6.1 | v0.6.1's own `bench/` | `194077dc` (v0.6.1) |
| render-scale, regression-baseline | v0.6.1 | `bench/` of the 0.7.0 capture commit `69359099e40313bd9aadcfd2d03229b802138c21` | `ef887bc0e625e18fe98cc6acd8a763aacb08350b` (local, not published) |
| xlsx | v0.6.1 | `bench/` of the 0.7.0 capture commit `69359099e40313bd9aadcfd2d03229b802138c21` | `fa59c91c211e7c31e3a47ea662b2c9656ff15d00` (local, not published) |
| formula, formula-engines, formula-matched | v0.6.1 engine | `bench/` of the 0.7.0 capture commit `69359099e40313bd9aadcfd2d03229b802138c21` | `69359099e40313bd9aadcfd2d03229b802138c21` |

The suites in the first row have no code changes in `bench/` between the 0.7.0 capture commit and 0.6.1, other than the machine label.

The render and XLSX benches changed after 0.6.1:

- The render bench now draws a real frame on each repaint.
- Each timed scroll step now starts from a presented frame.
- The regression matrix now uses 5 warm-up samples.
- The XLSX bench now reads memory after a full collection, and measures each call's allocation in a second worker with the collector off (protocol v3).

So 0.6.1 runs the same render and XLSX code as 0.7.0. To reproduce these three suites:

1. Check out `v0.6.1` and replace `bench/` with `bench/` from `69359099e40313bd9aadcfd2d03229b802138c21`. Keep `bench/results` from v0.6.1. Do not change `packages/`.
2. Commit the result. The render captures recorded `ef887bc0e625e18fe98cc6acd8a763aacb08350b` and the XLSX capture `fa59c91c211e7c31e3a47ea662b2c9656ff15d00`; the benchmark code of the 0.7.0 capture commit equals both for these suites.
3. Build the packages, then run each suite through `src/capture-scope.ts` with `--code-ref 194077dc797f2fc03bb47beca409c84dcaed81f0`, on CPU 4, with `BENCH_MEMORY_MAX=8G`.

The formula engine suites run in the 0.7.0 checkout with `SHEETWRITE_BENCH_ENGINE_ROOT` set to a built v0.6.1 checkout and `SHEETWRITE_BENCH_BASELINE_VERSION=0.6.1`. In those suites, the rows that the 0.6.1 engine cannot run are left out, and the comparison lists them as new in 0.7.0.

The 0.7.0 formula suite ran in output mode, because its regression gate against the committed 0.6.0 baseline fails on one fixed-byte row (+99 B, listed below). Output mode writes `bench/results/formula-results.json`, the gate baseline. So the capture is kept at `bench/results/releases/0.7.0/formula-results.json`, and the gate baseline is the 0.6.0 file again. `relocatedArtifacts` in `bench/results/release-capture-metadata.json` gives the new path. The comparison reads the capture from there and checks it against its unchanged scope receipt, so this command reproduces `bench/results/release-comparison.json`:

```sh
cd bench && bun src/release-comparison.ts --baseline-results-dir results/releases/0.6.1
```

## Mac XLSX against 0.6.1

The Mac release capture measures 0.7.0 only. The Mac XLSX comparison with 0.6.1 comes from a separate fair pair, not from that capture:

- 0.6.1 (v0.6.1 packages with the benchmark code above) and 0.7.0 (`69359099e40313bd9aadcfd2d03229b802138c21`) both run `bun run bench:xlsx --baseline-root <pre-0.5.0 codec checkout>`, in one quiet session with sleep prevented.
- Both sides use the Linux-built packages, and their XLSX benchmark files are byte-identical.
- The runs are interleaved A B B A B A A B, 4 runs per version.
- Each value is the median of the 4 runs' medians. The A/A band is the larger of the two versions' |median of the first two runs / median of the last two − 1|.
- Check: the pre-0.5.0 codec rows, which are identical code on both sides, agree within 0.0–1.8% between the two versions, so the pair is fair.
- The earlier single direct 0.6.1 run is kept in the raw data and is not used.

The Mac render-scale comparison uses one 0.6.1 run of `src/render-driver.ts` with the same arguments as `bench:render:scale`, under the render benchmark code above, in a quiet session with no sleep. Raw data, in `bench/results/machines/mac/comparison-0.6.1/`:

- `render-scale-0.6.1.json`: the 0.6.1 render-scale run.
- `xlsx-fair-pair/run<N>-<version>.json`: the 8 XLSX runs, in order.
- `xlsx-0.6.1-direct-unused.json`: the earlier direct XLSX run, which is not used.

## Rows slower than 0.6.1

The comparison holds 1,133 rows that 0.7.0 and 0.6.1 both measure (Linux release comparison, the version comparison on both machines, and the Mac render-scale and XLSX pairs). 691 rows are at least 5% faster or smaller in 0.7.0, 403 are within 5%, and 34 are slower or larger by more than their A/A band. Each of the 34 has a stated reason:

| Suite | Row | Machine | 0.6.1 | 0.7.0 | Ratio | A/A band | Reason |
|---|---|---|---:|---:|---:|---:|---|
| xlsx | `summaries[engine=current;scenario=rich;operation=export].retainedAfterGcDeltaBytes` | Mac (M5 Pro) | 1,639,868 | 4,269,346 | 2.603× | 0.1% | JIT-pinned: retained only through JavaScriptCore's pending background compilation, not Sheetwrite objects; with concurrent JIT off 1.11–1.13×, the accepted compiled-code cost |
| xlsx | `summaries[engine=current;scenario=compression-ratio;operation=reject].allocatedBytes` | Linux (i9-12900H) | 52,224 | 101,376 | 1.941× | 15.6% | moves in 16 KB heap-block steps (3 × 16,384 B); a fixed first-call cost with fewer objects than 0.6.1; the 0.6.1 value does not reproduce |
| core-paths | `scenarios[id=row-bridge-insert].timing` | Linux (i9-12900H) | 9.928 | 17.19 | 1.732× | none (one capture per side) | harness artifact: 2 samples, bimodal first sample; isolated 40-round ABBA 0.76× of 0.6.1 |
| xlsx | `summaries[engine=current;scenario=shared-style;operation=export].retainedAfterGcDeltaBytes` | Mac (M5 Pro) | 1,535,630 | 2,482,350 | 1.617× | 0.1% | JIT-pinned: retained only through JavaScriptCore's pending background compilation, not Sheetwrite objects; with concurrent JIT off 1.11–1.13×, the accepted compiled-code cost |
| xlsx | `summaries[engine=current;scenario=compression-ratio;operation=reject].allocatedBytes` | Mac (M5 Pro) | 68,608 | 101,376 | 1.478× | 8.8% | moves in 16 KB heap-block steps (3 × 16,384 B); a fixed first-call cost with fewer objects than 0.6.1; the 0.6.1 value does not reproduce |
| interaction | `values.dirty100Bytes` | Linux (i9-12900H) | 5,679 | 8,224 | 1.448× | none (one capture per side) | accepted |
| version comparison | `engine download, Brotli (size, not speed) (full engine)` | Linux (i9-12900H) | 433,242 | 570,576 | 1.317× | 0.0% | accepted: engine split in 0.8.0 |
| version comparison | `engine download, Brotli (size, not speed) (full engine)` | Mac (M5 Pro) | 433,242 | 570,576 | 1.317× | 0.0% | accepted: engine split in 0.8.0 |
| version comparison | `engine download, Brotli (size, not speed) (default engine)` | Linux (i9-12900H) | 310,960 | 398,420 | 1.281× | 0.0% | accepted: engine split in 0.8.0 |
| version comparison | `engine download, Brotli (size, not speed) (default engine)` | Mac (M5 Pro) | 310,960 | 398,420 | 1.281× | 0.0% | accepted: engine split in 0.8.0 |
| core-paths | `scenarios[id=node-cold-init].timing` | Linux (i9-12900H) | 15.03 | 18.52 | 1.233× | none (one capture per side) | accepted: same cause as the engine size |
| data | `sheetwrite.1000.stats.edit` | Linux (i9-12900H) | 20.78 | 24.41 | 1.175× | 8.9% | accepted: single-core JIT artifact |
| render-scale | `results[engine=sheetwrite;rows=10000;scenarioId=edit-open.top-left]` | Linux (i9-12900H) | 0.3045 | 0.3330 | 1.094× | 3.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000;scenarioId=edit-open.top-left]` | Linux (i9-12900H) | 0.3060 | 0.3317 | 1.084× | 3.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000;scenarioId=edit-commit.middle]` | Linux (i9-12900H) | 0.8304 | 0.8957 | 1.079× | 3.3% | accepted: editor commit, about 0.07 ms |
| render-scale | `results[engine=sheetwrite;rows=100000;scenarioId=edit-open.top-left]` | Linux (i9-12900H) | 0.3075 | 0.3245 | 1.055× | 3.3% | accepted: editor open up to 1.09× |
| formula | `workloads[id=formula-constant-edit;size=100000].stat (default engine)` | Linux (i9-12900H) | 0.04270 | 0.04482 | 1.050× | 4.7% | cold first-edit measure; flat against 0.6.1 in the same capture's formula-engines (1.00); warm 0.977–1.025 |
| render-scale | `results[engine=sheetwrite;rows=100000;scenarioId=edit-open.top-left]` | Mac (M5 Pro) | 0.03312 | 0.03469 | 1.048× | 2.3% | accepted: editor open up to 1.09× |
| formula | `workloads[id=scalar-edit-affects-1;size=1].allocationStat.retainedBytes (full engine)` | Linux (i9-12900H) | 2,423 | 2,538 | 1.047× | 0.0% | accepted: fixed-byte retained rows |
| render-scale | `results[engine=sheetwrite;rows=1000;scenarioId=edit-open.bottom-right]` | Mac (M5 Pro) | 0.03282 | 0.03438 | 1.047× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=100000;scenarioId=edit-open.bottom-right]` | Mac (M5 Pro) | 0.03348 | 0.03499 | 1.045× | 2.3% | accepted: editor open up to 1.09× |
| formula | `workloads[id=paged-eviction;size=8192].allocationStat.retainedBytes (full engine)` | Linux (i9-12900H) | 90,980 | 94,752 | 1.041× | 0.0% | accepted: fixed-byte retained rows |
| formula | `workloads[id=paged-eviction;size=8192].allocationStat.retainedBytes (default engine)` | Linux (i9-12900H) | 90,980 | 94,736 | 1.041× | 0.0% | accepted: fixed-byte retained rows |
| formula | `workloads[id=scalar-edit-affects-1;size=1].allocationStat.retainedBytes (default engine)` | Linux (i9-12900H) | 2,423 | 2,522 | 1.041× | 0.0% | accepted: fixed-byte retained rows |
| render-scale | `results[engine=sheetwrite;rows=10000;scenarioId=edit-open.bottom-right]` | Linux (i9-12900H) | 0.2930 | 0.3049 | 1.041× | 3.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=10000;scenarioId=edit-open.top-left]` | Mac (M5 Pro) | 0.03407 | 0.03539 | 1.039× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000;scenarioId=edit-open.middle]` | Mac (M5 Pro) | 0.03324 | 0.03452 | 1.039× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=100000;scenarioId=edit-open.middle]` | Mac (M5 Pro) | 0.03346 | 0.03467 | 1.036× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=10000;scenarioId=edit-open.bottom-right]` | Mac (M5 Pro) | 0.03334 | 0.03443 | 1.033× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000;scenarioId=edit-open.top-left]` | Mac (M5 Pro) | 0.03373 | 0.03471 | 1.029× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000000;scenarioId=edit-open.middle]` | Mac (M5 Pro) | 0.03296 | 0.03390 | 1.029× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=10000;scenarioId=edit-open.middle]` | Mac (M5 Pro) | 0.03310 | 0.03401 | 1.028× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000000;scenarioId=edit-open.bottom-right]` | Mac (M5 Pro) | 0.03263 | 0.03353 | 1.028× | 2.3% | accepted: editor open up to 1.09× |
| render-scale | `results[engine=sheetwrite;rows=1000000;scenarioId=edit-open.top-left]` | Mac (M5 Pro) | 0.03349 | 0.03425 | 1.023× | 2.3% | accepted: editor open up to 1.09× |

Ratio is 0.7.0 / 0.6.1 of the medians. The A/A band is the same-version difference that each suite shows on its own:

- Render and XLSX on Linux: the 95th percentile of |ratio − 1| over the rows that run identical third-party code on both sides (Handsontable, the pre-0.5.0 XLSX codec).
- Formula: the larger difference between two captures of the same engine on each side.
- Version comparison: the ABC rounds against the CBA rounds.
- Mac XLSX fair pair: the first two runs against the last two.

Suites with one capture per side and no control rows have no band.
