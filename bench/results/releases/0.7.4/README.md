# 0.7.4 baseline for the 0.8.0 release comparison

These results are the 0.7.4 side of `bench/results/release-comparison.json`. All of them were measured on the Linux benchmark machine (i9-12900H) with an 8 GiB memory cap per suite, in the same session and toolchain as the 0.8.0 side (Bun 1.4.5, Playwright 1.66).

0.8.0's benchmark code has changed since 0.7.4 in every suite, so the 0.7.4 suites run 0.8.0's benchmark code on the v0.7.4 packages wherever it runs there. Where 0.7.4's API differs, a benchmark-only patch (in `harness-patches/`) adapts it. No patch changes `packages/`; each receipt's `engineCommit` is v0.7.4 (`7c2b2613d8bd303275d16b25e14739ca0f2b89a1`) and its `harnessPatchSha256` names its patch.

| Suites | Packages | Benchmark code | Recorded harness commit |
|---|---|---|---|
| render-scale, paged, data, core-paths, chart-tracking, pivot, xlsx | v0.7.4 | `bench/` of develop `7dcb83151a066a96168e502bba403c632799eb0b` (the same benchmark code as the 0.8.0 capture commit for these suites), with the patches below | `ecbba4bfb209ab098f3ed2a355f9aebb90d7af5e` (local, not published) |
| regression-baseline | v0.7.4 | as above, plus the render-gate patch | `963663769e5b3e6d6f56257369ce1f328e67742a` (local, not published) |
| interaction | v0.7.4 | v0.7.4's own `bench/`, with Playwright raised to 1.66 | `baabec56dd02edd4b74f3ed0c28fbd1b1a24066e` (local, not published) |
| formula, formula-primary | v0.7.4 engine | `bench/` of the 0.8.0 capture commit `10fc274d2d1f519ebfb2d4799e64218b3a26d2a5` | `10fc274d2d1f519ebfb2d4799e64218b3a26d2a5` |

## Benchmark patches

| Patch | Suite | What it changes | Can it move a number? |
|---|---|---|---|
| `data-0.7.4.patch` | data | 0.7.4's `autoFilterValues` takes no filter scope, so the `autofilter-dropdown` row calls it without one and finds the sheet's AutoFilter directly. | No. The scope lookup is outside the timed call; the timed call lists the same column. |
| `core-paths-0.7.4.patch` | core-paths | Imports `SyncCoordinator` and `rebaseDocumentOperations` from core's index, where 0.7.4 exports them, instead of `sync-entry.js`. | No. Import path only. |
| `pivot-0.7.4.patch` | pivot | Uses v0.7.4's own `pivot-bench.ts`. 0.7.4's pivot definitions have no label or value filter fields and no slicer cases, and its header rows differ. | The build, value-edit, key-edit and MAX rows time the same work. The slicer rows exist only in 0.8.0 and are reported as new. |
| `render-0.7.4.patch` | render-scale, regression-baseline | Drops the check that `formatted-paint` builds no `Intl` number formatter, which 0.7.4 does build. | No. The check runs after the timed samples. |
| `render-gate-0.7.4.patch` | regression-baseline | Expects 0.7.4's formatter resource report, which also counts date-time formatters. | No. Validation only. |

The regression-baseline receipt records `render-regression-0.7.4.patch`, which is the render patch followed by the render-gate patch.

The interaction suite drives the docs site's performance showcase, and 0.7.4's docs site needs 0.7.4's own `bench/` to build. So it runs v0.7.4's benchmark code, whose `interaction-bench.ts` differs from 0.8.0's only in where two helpers are imported from. Playwright is raised to 1.66 so that both sides drive the same Chromium build.

The data receipts on both sides record the data patch (`harnessPatchSha256`), as the comparison requires for its harness check.

## Formula suites

The formula suites run in the 0.8.0 checkout with `SHEETWRITE_BENCH_ENGINE_ROOT` set to a built v0.7.4 checkout, `SHEETWRITE_BENCH_ENGINE_REF=v0.7.4`, `SHEETWRITE_BENCH_BASELINE_VERSION=0.7.4` and `SHEETWRITE_BENCH_RELEASE=0.8.0`, on CPUs 0-6 and 8-19, as on the 0.8.0 side.

- `formula` (resident) measures 0.7.4's full engine, `packages/formulas`, against 0.8.0's primary module with every family preloaded.
- `formula-primary` measures 0.7.4's default engine, `packages/wasm`, against 0.8.0's primary module with only the `memory` family.

Rows that the 0.7.4 engine cannot run are left out, and the comparison lists them as new in 0.8.0.

## Reproduce

1. Build v0.7.4. Replace its `bench/` (except `bench/results`) with `bench/` from `7dcb83151a066a96168e502bba403c632799eb0b`, apply the patches in `harness-patches/`, and commit.
2. Run each suite through `src/capture-scope.ts --code-ref v0.7.4` on CPU 4, with `BENCH_MEMORY_MAX=8G`, passing the suite's patch as `--harness-patch`.
3. For interaction, use v0.7.4's own `bench/` with `@playwright/test` at `~1.66.0`.
4. Run the two formula suites from the 0.8.0 checkout as described above.
5. From `bench/` of this tree:

```sh
bun src/release-comparison.ts --baseline-results-dir results/releases/0.7.4
```
