# 0.7.4 baseline for the 0.8.0 release comparison

These results are the 0.7.4 side of `bench/results/release-comparison.json`. They were measured on the Linux benchmark machine (i9-12900H), in the same machine state and toolchain as the 0.8.0 side: each suite ran on 0.7.4 and then on a first 0.8.0 build, one exclusive capture at a time, and the 0.8.0 side was measured again at the release commit later the same day, after a fix to the grid's active-cell overlay. The formula suites' 0.7.4 side was measured again with it, so that it ran under the release commit's harness. Every capture used an 8 GiB memory cap per suite, Bun 1.4.5, Node 26.15.0, Playwright 1.66 and engines built with mbx 2.1. `release-capture-metadata.json` gives the machine state (profile, turbo, energy preference, frequency cap). The Mac's 0.7.4 results are in `bench/results/machines/mac/releases/0.7.4/`.

0.8.0's benchmark code has changed since 0.7.4 in every suite, so the 0.7.4 suites run 0.8.0's benchmark code on the v0.7.4 packages wherever it runs there. Where 0.7.4's API differs, a benchmark-only patch (in `harness-patches/`) adapts it. No patch changes `packages/`: each receipt's `engineCommit` is v0.7.4 (`7c2b2613d8bd303275d16b25e14739ca0f2b89a1`), and its `harnessPatchSha256` names its patch.

| Suites | Packages | Benchmark code | Recorded harness commit |
|---|---|---|---|
| render-scale, paged, data, core-paths, chart-tracking, pivot, xlsx, regression-baseline | v0.7.4 | `bench/` of develop `4e9b9d44f84ea8d3ccca128cdec0639ea3bea2f0` (the same `bench/` as the 0.8.0 capture commit `a5169e39bc85a0fb445904ee4df921f74179ffad`), with the patches below | `d649c3dd88459f7c0eee69f7e9dd9f1a9d54a581` (local, not published) |
| interaction | v0.7.4 | v0.7.4's own `bench/`, with Playwright raised to 1.66 | `638d800cf1da33726dfbfda798090826658822a5` (local, not published) |
| formula, formula-primary | v0.7.4 engine | `bench/` of the 0.8.0 capture commit `a5169e39bc85a0fb445904ee4df921f74179ffad` | `a5169e39bc85a0fb445904ee4df921f74179ffad` |

## Benchmark patches

| Patch | Suite | What it changes | Can it move a number? |
|---|---|---|---|
| `data-0.7.4.patch` | data | 0.7.4's `autoFilterValues` takes no filter scope, so the `autofilter-dropdown` row calls it without one and finds the sheet's AutoFilter directly. | No. The scope lookup is outside the timed call, and the timed call lists the same column. |
| `core-paths-0.7.4.patch` | core-paths | Imports `SyncCoordinator` and `rebaseDocumentOperations` from core's index, where 0.7.4 exports them, instead of `sync-entry.js`. In `paged-evicted-revisit`, the data source declares `capabilities.protocol: 2` and returns its pages with `protocol: 2`, which 0.7.4's data source controller requires and 0.8.0 removed. | No. The import path is not timed, and the protocol field is a constant on the same pages and requests. |
| `pivot-0.7.4.patch` | pivot | Uses v0.7.4's own `pivot-bench.ts`. 0.7.4's pivot definitions have no label or value filter fields and no slicer cases, and its header rows differ. | The build, value-edit, key-edit and MAX rows time the same work. The slicer rows exist only in 0.8.0 and are reported as new. |
| `render-0.7.4.patch` | render-scale, regression-baseline | Drops the check that `formatted-paint` builds no `Intl` number formatter, which 0.7.4 does build. | No. The check runs after the timed samples. |
| `render-gate-0.7.4.patch` | regression-baseline | Expects 0.7.4's formatter resource report, which also counts date-time formatters. | No. Validation only. |

The regression-baseline receipt records `render-regression-0.7.4.patch`, which is the render patch followed by the render-gate patch.

core-paths' data validation rows write their rules in the `comparison` form 0.8.0 keeps. 0.7.4 already accepts that form, so they need no patch.

The interaction suite drives the docs site's performance showcase, and 0.7.4's docs site needs 0.7.4's own `bench/` to build. So it runs v0.7.4's benchmark code, whose `interaction-bench.ts` differs from 0.8.0's only in where two helpers are imported from. Playwright is raised to 1.66 so that both sides drive the same Chromium build. Its receipt was written by the 0.8.0 checkout's `capture-scope.ts`, so it records the same fields as the others.

The data receipts on both sides record the data patch (`harnessPatchSha256`), as the comparison requires for its harness check.

## Formula suites

The formula suites run in the 0.8.0 checkout with `SHEETWRITE_BENCH_ENGINE_ROOT` set to the built v0.7.4 checkout, `SHEETWRITE_BENCH_ENGINE_REF=v0.7.4`, `SHEETWRITE_BENCH_BASELINE_VERSION=0.7.4` and `SHEETWRITE_BENCH_RELEASE=0.8.0`. They run on one thread of each performance core except the one CPU 7 shares (`0,2,4,8,10`), as on the 0.8.0 side.

- `formula` (resident) measures 0.7.4's full engine, `packages/formulas`, against 0.8.0's primary module with every family preloaded.
- `formula-primary` measures 0.7.4's default engine, `packages/wasm`, against 0.8.0's primary module with only the `memory` family.

Rows that the 0.7.4 engine cannot run are left out, and the comparison lists them as new in 0.8.0.

## Local builds

Both sides' engines are local builds made the same way, not the published npm bytes. A local build of v0.7.4 differs from npm's 0.7.4 by 66 bytes (`packages/wasm`) and 249 bytes (`packages/formulas`) with the same Rust toolchain pin. The version comparison in `bench/results/version-comparison/0.8.0/` installs npm's 0.6.1 and 0.7.4 and the packed 0.8.0 packages.

## Reproduce

1. Build v0.7.4 (`bun install --frozen-lockfile && bun run build:packages`). Replace its `bench/`, except `bench/results`, with `bench/` from `a5169e39bc85a0fb445904ee4df921f74179ffad`. Apply the patches in `harness-patches/` (data, core-paths, render, render-gate), take `bench/src/pivot-bench.ts` from v0.7.4, and commit.
2. Run each suite through `src/capture-scope.ts --code-ref v0.7.4` under the machine's benchmark runner, with `BENCH_MEMORY_MAX=8G`, passing the suite's patch as `--harness-patch`.
3. For interaction, use v0.7.4's own `bench/` with `@playwright/test` at `~1.66.0`.
4. Run the two formula suites from the 0.8.0 checkout as described above.
5. From `bench/` of this tree:

```sh
bun src/release-comparison.ts --base-ref v0.7.4 --baseline-results-dir results/releases/0.7.4
```
