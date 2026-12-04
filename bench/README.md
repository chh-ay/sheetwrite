# Sheetwrite vs Handsontable — performance benchmarks

A rigorous, reproducible comparison between **Sheetwrite** (`@sheetwrite/core` — a
canvas-rendered grid over a Rust→WASM columnar store) and **Handsontable**
(`handsontable`, the popular JS data grid) across the operations that decide how
a grid feels at scale: load, read, edit, sort, filter, aggregate, scroll, and
navigate.

Release captures always measure the latest released version of each comparison engine; artifacts record the exact installed versions (and the XLSX baseline commit) measured.

Two benchmarks, run independently:

| Benchmark | Where | What it answers |
|---|---|---|
| **Data layer** (`bun run bench:data`) | headless (Bun) | How fast is each engine's *data* model — ingest, windowed read, edit, sort, filter, aggregate — and how much memory does Sheetwrite's columnar store use? |
| **Render** (`bun run bench:render`) | real browser | How does each engine *render and respond* at 100k–1M rows — initial paint, sustained scroll, edit latency, row altering, keyboard navigation? |

The split is deliberate and honest: Handsontable is a DOM grid and **cannot
virtualize without a browser layout engine**. Headless (happy-dom) it renders
*every* row — a single 100k construct measured ~26 s, materializing ~131k
`<tr>`s — so the at-scale, apples-to-apples comparison must happen in a real
browser. The data-layer bench therefore runs Handsontable only where it
completes headlessly (1k/10k) and pushes Sheetwrite to 1M to show its scaling;
the browser bench carries the at-scale head-to-head.

The formula benchmark also exposes `bun run bench:formula --grid-constant-edit`.
It loads 100,000 formulas and measures single-cell `SheetwriteStore.applyTransaction`
edits, the same source-replacement path that Grid uses. The edit alternates two
constants, checks the computed value after each edit, and reports ten samples
after two warmups. The scalar `formula-constant-edit` workload covers the same
edit without core. Core always loads this checkout's engine.

### Incremental pivot benchmark

Build the engine with `bun run build:wasm`, then run
`bun bench/src/pivot-bench.ts --output <artifact.json>` through the machine's
benchmark runner. The fixture has 100,000 source rows, three row fields, one
column field, and two value fields (SUM and AVERAGE), with totals and subtotals.
Source loading is outside the timed build. Each build removes and reinstalls the
definition. A value edit changes one numeric source cell without changing its
keys. A key edit moves the first row field of the first source row out of its
group and back. That row is the label row of one group at each row level, so
each of those groups must find its next label row. A second pivot with the same
axes and one MAX field measures extreme removal: each edit lowers or restores
the largest value of one leaf group, so the cache must read the next largest
value from its counted set. Outside the timed loop, the script checks the MAX
with the extreme present and removed. After three warmups, fifteen samples
compare each full cache build with batches of 100 edits of each kind. The JSON
reports the timing distributions, the three speedups, output status, and the
increase in retained engine bytes for the SUM/AVERAGE pivot (cache and output).
The command exits unsuccessfully when any speedup is below the 100× target. It
needs no core or XLSX build.


### Saved-query refresh benchmark

Build the packages, then run `bun run bench:query-refresh` from `bench/` under
the machine's benchmark runner (`--rows <n>` changes the source size,
`--output <artifact.json>` keeps the result). A CSV source of 100,000 rows and
four columns refreshes into its output table, which already holds the previous
result. Each of nine samples, after two warmups, is one `QuerySession.refresh`:
fetch, parse, execute, lay out the block and commit it. The run checks the
table's last row after every refresh.

### Engine memory-release gate

From the repository root, run `bun bench/src/engine-memory-release-bench.ts --compare <detached-base-worktree> --output <artifact.json>` under the machine's benchmark runner, keeping one CPU slot for all rounds. Both worktrees need release-built engines. Each worktree's core loads its own engine: a worktree whose engine is split into families loads every family in Node, and an older worktree is initialized with its full engine, `@sheetwrite/formulas`, so both sides have every function resident. The `wasm`/`formulas` rows below are captures from before 0.8.0, when the two engines were measured separately.

The harness discards forty warmups and records twenty-one samples for edit, read, ingest, and recalculation. Each sample covers 1,024 edits, 2,048 scrolling windows, one 100,000-row ingest, or 32 recalculations, respectively, so JSC tier-up and finalizer scheduling do not dominate a short batch. It runs three A/A controls, then five alternating ABBA/BAAB rounds; the artifact retains every sample, per-round medians, the A/A noise band, and the median-of-round-medians verdict. Ordinary paths may not exceed a 3% slowdown beyond the measured A/A spread. Use `--metric read` with Bun's `--cpu-prof` to isolate read-loop profiles on either worktree.

Use `--mode memory --output <artifact.json>` for million-row dense-clear, paged dirty-edit, and large-clear history scenarios. It checks preserved values, undo/redo, no history materialization during migration, a cleared WeakRef to the retired memory, and lower committed WASM/process memory. JavaScript heap is JSC's non-external heap (`heapSize - extraMemorySize`); external accounting is retained separately because JSC counts WASM/ArrayBuffer backing allocations there. Process memory is RSS after five full-GC/event-loop turns, not an estimate from that external counter.

The ordinary-path captures below compare `5a16a55` with the memory-release stack on Bun 1.4.3, using runner slot 4. The read profiles and longer warmed batches are retained in `results/engine-memory-release-{read-profiles,paths-wasm,paths-formulas}.json`. The memory observations below use the formula/spill overlay transfer on Bun 1.4.3 and runner slot 8.

Memory observations below are MiB before → after, after five GC/event-loop turns. Empty-dense is a new million-row, three-column dense store with no data. Dense-clear keeps ten populated rows of the same store. Paged-dirty has a million logical rows, a transient 200,000-row page load under a 64 KiB clean-cache budget, and two dirty edits. Large-clear-history keeps the compact inverse of a three-column million-row clear. The fresh floor is the WASM memory of a store newly built with the same surviving content and row count, plus the compact history bytes. The scenarios run in sequence in one engine.

| Engine | Scenario | WASM MiB | Fresh floor MiB | Non-external JS heap MiB | Process RSS MiB | Pause ms |
| --- | --- | --- | --- | --- | --- | --- |
| wasm | empty-dense | 38.44 → 38.44 | 38.44 | 5.61 → 5.62 | 111.01 → 109.31 | 47.39 |
| wasm | dense-clear | 101.06 → 38.44 | 38.44 | 5.63 → 5.64 | 180.89 → 118.54 | 43.34 |
| wasm | paged-dirty | 38.44 → 1.19 | 1.19 | 5.65 → 5.66 | 136.68 → 82.93 | 3.73 |
| wasm | large-clear-history | 101.12 → 75.75 | 75.75 (38.56 + 37.19 history) | 7.81 → 7.83 | 197.33 → 160.97 | 223.57 |
| formulas | empty-dense | 38.44 → 38.44 | 38.44 | 5.68 → 5.69 | 109.84 → 109.77 | 45.38 |
| formulas | dense-clear | 101.06 → 38.44 | 38.44 | 5.71 → 5.72 | 178.77 → 116.39 | 42.98 |
| formulas | paged-dirty | 38.44 → 1.19 | 1.19 | 5.72 → 5.73 | 134.92 → 81.89 | 3.22 |
| formulas | large-clear-history | 101.12 → 75.75 | 75.75 (38.56 + 37.19 history) | 7.89 → 7.90 | 197.34 → 162.70 | 251.62 |

Release never grows the WASM memory, and every scenario lands on its fresh floor. The transfer is sized by content, not row count: runs of empty or default values are encoded as runs, and the new instance decodes from a JavaScript buffer through a bounded 64 KiB reader straight into its final vectors, so no full transfer image stays in its heap. All eight retired-memory WeakRefs cleared. Raw bytes and pause measurements are in `results/engine-memory-release-memory-{wasm,formulas}.json`. These local captures are not portable memory ceilings.

| Engine | Baseline raw B | Changed raw B | Baseline Brotli B | Changed Brotli B | Brotli increase B |
| --- | --- | --- | --- | --- | --- |
| wasm | 848920 | 868980 | 250156 | 253254 | 3098 |
| formulas | 1131855 | 1152337 | 338151 | 341843 | 3692 |

Brotli uses quality 11; the size baseline is stack top `89222d66` (#102), rebuilt with the same toolchain. Exact byte counts are retained in `results/formula-spill-transfer-sizes.json`. Dense calculated overlays encode absent slots as runs; paged overlays transfer only occupied slots, including their compact error codes. Core boot creates only its collectible instance. The published synchronous exports initialize once, on first use, from the module that instance compiled, and the first instance marks the published loader ready. A fresh-process regression counts real instances to guard against a second eager boot instance.

Ordinary-path verdicts (milliseconds per operation; 3 A/A controls, then 5 ABBA rounds on slot 4; the A/A spread is the maximum absolute paired-control delta):

| Engine | Path | A median ms | B median ms | Delta | A/A spread | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| wasm | edit | 0.0031 | 0.0032 | +3.05% | 12.11% | pass |
| wasm | scroll/read | 0.0059 | 0.0059 | +0.64% | 1.19% | pass |
| wasm | ingest | 33.108 | 33.337 | +0.69% | 1.39% | pass |
| wasm | recalculation | 0.6959 | 0.6996 | +0.53% | 2.13% | pass |
| formulas | edit | 0.0031 | 0.0030 | −1.59% | 5.77% | pass |
| formulas | scroll/read | 0.0058 | 0.0059 | +1.91% | 5.39% | pass |
| formulas | ingest | 33.463 | 33.313 | −0.45% | 0.53% | pass |
| formulas | recalculation | 0.6956 | 0.6941 | −0.22% | 1.25% | pass |

Every path is within the A/A noise plus 3 points; these measurements do not show a speedup. Every unrounded per-round median, raw sample and A/A control is in `results/engine-memory-release-paths-{wasm,formulas}.json`.

The adapter lifetime microbenchmark measures real React, Vue, and Svelte
mount/unmount and mount/reset/unmount commits, with direct Grid mounting and
selection controls. Each workload runs in a fresh process to prevent queued
rendering from contaminating other workloads. Initialization is excluded; each
workload discards 30 warmup iterations and reports the median of seven
150-iteration samples in microseconds. Run from the repository root (increase
`ADAPTER_BENCH_ITERATIONS` to reduce noise, or set `ADAPTER_BENCH_WORKLOAD` to run
one named workload):

```sh
taskset -c <idle-core> timeout 1200 bun \
  --preload ./test-setup.ts --preload ./test-setup-svelte.ts \
  bench/src/adapter-lifetime-bench.ts
```

Compare the same harness on both revisions using A/A control captures followed
by alternating ABBA rounds; compare medians of each round's paired medians.
Use the same Svelte client-runtime preload in the baseline checkout: a server
`untrack` implementation changes reactive scheduling and invalidates comparison.
The recorded gate in `results/adapter-lifetime-gate.json` includes two A/A controls
and five alternating ABBA rounds on CPU 4. Control medians changed by -0.1% and
-0.5%; adapter medians improved by 15.8–37.8%. A/A spread reached 16.2%, so these
captures establish no regression rather than a precise speedup claim.


─────────────────────────────────────────────────────────────────────────────

## Methodology

### Dataset (`src/dataset.ts`)

A single **seeded, deterministic** generator (`mulberry32(seed)`) produces
`N` rows × 5 columns — `id` (number), `date` (text), `customer` (text), `city`
(text), `amount` (number). A given `(rows, seed)` always yields byte-identical
content, so every workload runs over the *same* data on both engines and results
reproduce across machines and runs. Only the in-memory representation differs:
Sheetwrite ingests a **columnar** shape (a typed array per column — the layout
its WASM store consumes); Handsontable ingests the same logical rows as a
**row-major array-of-arrays**.

### Statistics (`src/stats.ts`)

Every workload is **warmed up** (untimed iterations to reach JIT/allocator/cache
steady state), then a larger set of **timed iterations** is collected and reduced
to **median + p95** rather than a mean — a single GC pause or scheduler hiccup
cannot dominate the headline number. The median is the mean of the two middle
values of an even sample, and p95 is linearly interpolated between the two
nearest ranks (`median` and `quantile`). A few recorded protocols keep the
nearest-rank or upper-middle rule that their stored evidence was validated
with; `stats.ts` names those rules, and a new protocol version moves to the
shared ones. Cheap operations sample hundreds of times; expensive ones (1M-row
ingest) fewer. Iteration counts are encoded in `plan()` (data bench) and per
scenario (render bench).

### What's measured, and why

| Workload | Why it matters | Sheetwrite path | Handsontable path |
|---|---|---|---|
| Ingest | first-load cost | `new SheetwriteStore(workbook, columnar)` | `new Handsontable(el, { data, … })` |
| Window read | the per-frame render read | `store.getVisibleWindow(50×5)` | `hot.getData(r1,c1,r2,c2)` over the same range |
| Edit ×1000 | interactive typing | 1000 `applyTransaction` set patches | 1000 `setDataAtCell` (in `suspendRender`/`resumeRender`) |
| Sort | column sort | `store.setViewSort` (WASM) | `columnSorting` plugin |
| Filter | text filter | `store.filterBy(city, "Tokyo")` (WASM) | `filters` plugin (`contains`) |
| Aggregate | column math | `store.aggregate(amount, "sum")` (WASM) | plain-JS sum over `getSourceDataAtCol` |

Both engines agree on the data (e.g. the `city = "Tokyo"` filter selects 146 of
1000 rows, and `sum(amount)` matches to the cent on both), confirming the
workloads are equivalent.

### Formula-engine protocol

`bun run --filter '@sheetwrite/bench' bench:formula` measures deterministic
formula topologies from `src/formula-dataset.ts`; the reduced CI check is
`bench:formula:smoke`. Every fixture runs one untimed correctness pass before
sampling, validates representative results/errors after every timed iteration,
and preserves all five raw samples plus median/p95 in
`results/formula-results.json`. Formula memory is the exact WASM linear-memory
delta from isolated 1K/10K/100K-formula subprocesses.

#### Engine scenarios

From 0.8.0 one package, `@sheetwrite/wasm`, holds every function: a primary
module plus engine families that load on demand. `SHEETWRITE_BENCH_ENGINE`
chooses what a formula capture measures:

| Scenario | Rows | Engine on a split checkout | Engine on an older checkout |
| --- | --- | --- | --- |
| `resident` (default) | every row | the primary module with every family preloaded | its full engine, `packages/formulas` |
| `primary` | the rows of the 0.7 default engine | the primary module with only the `memory` family, which the allocation samples read | its default engine, `packages/wasm` |

`src/formula-engine.ts` decides the checkout's layout by
`packages/wasm/families.mjs`, sets `SHEETWRITE_ENGINE_FAMILIES` for the
scenario before the engine loads (Node's loader reads it at import and
otherwise preloads every family), and refuses to measure if the resident
families differ from the scenario's. A split resident capture also hashes each
family module it loaded, under `packages/wasm/pkg/families/<name>.wasm`.
Captures of an older checkout keep their engine hashes under the package they
loaded, `packages/wasm/pkg/*` or `packages/formulas/pkg/*`, and still
validate; the oldest filed both engines under `packages/wasm/pkg/*`.

Build the packages first. Run one capture at a time from `bench/` on an
otherwise idle machine. Release formula captures use the full available CPU
mask, not a one-core or two-core restriction: background WASM compilation can
otherwise contend with the timed main thread. Hold both benchmark slots and
the quiet lock exclusively so no build or second benchmark runs concurrently.
On the 20-logical-CPU release machine, the effective mask is `0-19`; slot 4
is only the reserved entry slot. `<bench-runner>` is the machine's benchmark
runner and `<lock-dir>` the folder that holds its slot and quiet locks:

```sh
BENCH_MEMORY_MAX=8G <bench-runner> --slot 4 \
  flock -x <lock-dir>/bench-slots/8.lock \
  flock -x <lock-dir>/quiet.lock taskset -c 0-19 \
  bun src/capture-scope.ts --label formula \
  --output results/capture-runs/formula.json \
  -- bun run src/formula-bench.ts
```

The suite covers independent parse/load and first recompute, safe-depth linear
chains, 100K fan-out, diamonds, shared/distinct ranges, cross-sheet ranges,
scalar edits affecting 0/1/1K/100K formulas, topology removal/addition, cycles,
removed-sheet `#REF!`, and error propagation. Gates are deliberately broad:
100K parse/load and recompute p95 must stay below 5 seconds and 100K formulas
below 256 MiB; timer-floor workloads are recorded but never ratio-gated.

`let-many` (10K and 100K) puts a LET in every row, the way modern workbooks
write them: even rows bind one name (`=LET(x,A1*$C$1,x+x+x)`), odd rows bind
three that build on each other. The timed edit changes `$C$1`, so every LET
recalculates. The other LET rows hold one LET over a 100K range, where LET
itself is under 0.1% of the time. Here each LET evaluation's own cost
shows: a LET formula took 2–5× the instructions of the same formula written
without LET, with 18–34 heap allocations per evaluation. Its ratio limit is
the 1.2 default until same-engine pairs calibrate it.

`round-many`, `concat-many`, `offset-many` and `indirect-many` (10K and 100K)
exist because the other rows did not exercise these shapes, so the gate could
not see their cost. Each puts one formula per row, and every formula reads
`$C$1`, which the timed edit changes. The shapes are
`=ROUND(A1*$C$1,2)`, `=A1&" "&$C$1` over text cells, `=OFFSET(A1,$C$1,0)` and
`=INDIRECT("A"&(ROW()+$C$1))`. Measured on develop before these rows existed
(10K formulas, first recalculation, against a plain formula of the same
shape), they took 3.3–11× the instructions, with 4–19 heap allocations per
formula: ROUND 4,512 against 1,083, concatenation 4,596 against 1,405, OFFSET
5,193 against 917, INDIRECT 10,137 against 917. Their ratio limits are the 1.2
default until same-engine pairs calibrate them.

`let-calls` (10K and 100K) is `let-many` with function calls as bindings:
even rows `=LET(x,ROUND(A1*$C$1,2),x+x+x)`, odd rows
`=LET(x,SUM(A2*$C$1,1),y,ROUND(x/3,2),z,y*x,x+y+z)`. The other LET rows bind
a function call in one formula only, where LET's own cost does not show.
Measured natively before LETs resolved function-call bindings to slots, a
100K recalculation of these formulas ran 1,398 M instructions, against 489 M
once they did. Its ratio limit is the 1.2 default until same-engine pairs
calibrate it.

Eight rows (10K and 100K formulas each) time how formulas bind to sheets,
defined names and tables, which the other rows never change after load:

- `name-define`: one formula per row, `=A1*2` in nine rows of ten and
  `=A1*Scale_k` in the tenth. The timed run defines the ten names
  `Scale_0`…`Scale_9` one at a time, as an edit session or a remote change
  does; a workbook load defines its names before its formulas.
- `name-define-unused`: the same run over `=A1*2` in every row, so no
  formula uses a name; defining names should cost only the names.
- `row-insert-names`: the same sheet with the names defined; the timed run
  inserts one row above everything, so every formula and name moves.
- `table-append-row`: table `Sales` with `=[@Amount]*2` in every body row and
  `=SUM(Sales[Amount])` beside it. The timed run appends a row: a value, the
  table grown by one row, and the column's formula in the new row.
- `sort-formula-column`: `=A1*2` in every row; the timed run sorts A:B by a
  fixed shuffle with `permuteRows`.
- `cell-move-refs`: `=A1*$D$1` in every row; the timed run moves D1 to D2
  with `moveCells`, as a cut and paste does, so every formula's reference
  follows the moved cell.
- `parse-load-qualified` and `parse-load-table`: `independent-parse-load` with
  `=Data!A1+Data!B1` on a second sheet, and with `=[@Amount]*2` in a table.
- `memory-import`: `importMemoryState` of a released engine whose formulas
  read another sheet, every tenth also through a defined name.

When these rows were added, each name or table change resolved every
formula of the workbook again and recalculated all of them, and a sort or a
memory import parsed every moved formula again; no other row times this.
Measured natively then (Mac), per timed run at 100K: `name-define` made
5.8 M heap allocations, `table-append-row` 3.4 M, `row-insert-names` 1.0 M,
`sort-formula-column` 0.9 M and `memory-import` 1.1 M. A table change now
binds only the formulas that use the table, and a name change only the
formulas whose text names a changed name. Their ratio limits are the 1.2
default until same-engine pairs calibrate them.

Four rows time paged storage (#325, R5). Each paged sheet loads its values as
clean pages inside a page load, the way datasource pages arrive:

- `paged-cell-reads` (100,000 rows): `=A{r}+B{r}*$C$1` in every row of a paged
  sheet; the timed edit changes `$C$1`, so every formula reads two loaded
  cells again, one at a time.
- `paged-insert-row` (1,000,000 rows, two loaded columns, 1,000 local edits):
  inserts one row at row 11; the untimed restore removes it again.
- `paged-range-loaded` (the same sheet): `rangeFullyLoaded` over both
  columns.
- `paged-eviction` (8,192 pages of 4 rows): one page load of the whole column
  through a cache that holds 512 pages, with the top 16 pinned by a viewport
  band, so every page it writes evicts the oldest one.

Measured natively on develop (Linux, instructions per timed run, perf
samples): `paged-cell-reads` ran 251 M, 41% of it in paged cell lookups, three
per cell read; `paged-insert-row` 1,905 M, 99% rebuilding the whole storage
cell by cell; `paged-range-loaded` 343 M, one full cell read per cell; and
`paged-eviction` 14.7 M, about 10% keeping the eviction order and most of the
rest writing the page one cell at a time. Their ratio limits are the 1.2
default until same-engine pairs calibrate them.

Five rows measure how functions read ranges (#325, R1). The shares below
come from a native replay of the timed runs on develop `d9827e1f`, perf
samples with inlined frames, at the sizes the rows first had (1,000 lookups,
10,000 ranks):

- `index-match-many` (200 lookups):
  `=INDEX($B$1:$B$100000,MATCH($C$1+r,$A$1:$A$100000,0))`. Each match lands
  near the top of the table. INDEX copied its whole area into values to
  return one cell: 99.8% of the run, a 2.4 MB allocation per formula.
- `rank-many` (4,000 rows): `=RANK.EQ(A{r},$A$1:$A$N)` in even rows and
  `=LARGE($A$1:$A$N,ROW())` in odd rows; the edit changes A1. Turning the
  column into values per formula was 94% of the run.
- `sort-unique-filter` (100,000 rows): one
  `=SORT(UNIQUE(FILTER(A1:A100000,B1:B100000<$D$1)))` over text keys; the
  edit narrows the filter to 500 rows. Converting ranges was 47%, the array
  steps 38%.
- `subtotal-filtered` (100,000 rows): `=SUBTOTAL(109,A1:A100000)` with every
  other block of 10 rows hidden by a filter. The per-row hidden check was 53%.
- `sparse-page-write` (100,000 × 10): one `setSparseBlock` inside a page
  load, 10% blank cells, half text. Per-cell writes were 90% (#572).

Their ratio limits are the 1.2 default until same-engine pairs calibrate them.

`sort-mixed-blanks` (10,000 and 100,000 rows) is `=SORT(A1:An)` over a
number, a text, a logical value and a blank cell in turn; the edit changes
A1. A blank compares equal to 0, "" and FALSE at once, so only a comparison
sort gives this order: no sort key can. The row checks the spilled text count
and value sum, which don't depend on the order. Its limit is the 1.2 default.

`take-sort-filter` (100,000 rows) times a chain of three row steps over a
three-column range,
`=TAKE(SORT(FILTER(A1:C100000,C1:C100000>$E$1),2,-1),1000)`, where the timed
run edits the threshold in E1. Each step picks rows of the range it read
instead of copying them, so the chain copies only the 1,000 rows it spills
(#325, R4). Its ratio limit is the 1.2 default until same-engine pairs
calibrate it.

`sort-rows-labels` (100,000 rows) and `sort-rows-numbers` (4,000 rows) sort
one column through `sortRowsMulti`, ascending then descending, as the sort
command does: labels like `L00042`, and numbers with many ties, below the
4,096 rows where a number column switches to a radix sort. Each run sorts the
same column again. The rows check a digest of both orders. Their limits are
the 1.2 default.

`spill-filter-same-range` (100,000 rows) is the `spill-filter-resize` spill,
`=FILTER(A1:A100000,B1:B100000)` with every row kept, where the timed run
edits A1 instead of the filter. The spill comes back over the same range and
only its anchor changes, so the row times a recalculation that compares the
reinstalled values with the old ones and wakes no reader of the other cells
(#325, R4). Its ratio limit is the 1.2 default until same-engine pairs
calibrate it.

`conditional-format-window` (10,000 and 100,000 visible cells) times one
render-window read, 100 columns wide, under three formula rules and one value
rule that cover the whole window: `=A1>$A$2`, `=AND(A1>B1,MOD(ROW(),2)=1)`
and `=SUM($A1:$C1)>12`. Nothing changes between reads, so the row times only
conditional-format evaluation and packing the window's cells. The
check counts the matched rule bits, which the harness also counts from the
same rules (#250). Its ratio limits are the 1.2 default until same-engine
pairs calibrate them.

Six rows time grouping, pivots, analysis functions and the version-history
diff, which no other row reaches. The first five are resident-scenario rows:
the 0.7 default engine had none of these functions, and the primary
scenario's matrix leaves them out.

- `groupby-sum` (100K source rows): `=GROUPBY(A1:B…,C1:C…,SUM,0,2)` over
  region text (10 values) and product text (100 values, each in one region),
  with subtotals. The timed run edits the first amount.
- `pivotby-percentof` (50K source rows): `=PIVOTBY(…,PERCENTOF,0,2,,1,,,2)`
  over the same keys by quarter, as shares of the grand total. 70K rows
  already pass PIVOTBY's work budget and give `#NUM!`.
- `pivot-rebuild` (100K source rows): the pivot benchmark's pivot (three row
  fields, one column field, SUM and AVERAGE) installed with `setPivots` and
  recalculated; restoring removes it.
- `getpivotdata-many` (1K cells): `GETPIVOTDATA` cells that each name one of
  the 100 groups of a pivot over 10K rows. The timed edit changes a cell
  nothing reads. GETPIVOTDATA depends on its pivot, so none of them
  recalculates; before 0.7.0 it was volatile and all of them did.
- `getpivotdata-source-edit` (1K cells): the same cells, but the timed edit
  changes one source value. The pivot updates its output, then every
  `GETPIVOTDATA` cell recalculates once.
- `analysis-calls` (10K formulas): SUMSQ, AGGREGATE, FORECAST.LINEAR and
  TEXTBEFORE in one formula per row, all reading the edited `$C$1`.
- `history-diff` (100K cells, both engines): the version-history diff kernel
  from the engine's checkout, on the version-history benchmark's 5,000 × 20
  sheet with 12,000 logged writes. The timed run creates a kernel, logs the
  writes and compares both versions until its page of 1,000 changes is full.
  The engine's window bytes are captured at setup, so it times the kernel.

Their ratio limits are the 1.2 default until same-engine pairs calibrate them.

Six rows (10K and 100K each) time closures. The 0.7 default engine had no
LAMBDA, helpers or data-model measures, so these rows are in the resident
scenario's matrix only; the primary scenario's matrix leaves them out.

- `map-lambda`, `reduce-lambda` and `byrow-lambda`: one formula over A1:A_n
  (A1:B_n for BYROW): `=MAP(A1:A_n,LAMBDA(x,x*$C$1+1))`,
  `=REDUCE(0,A1:A_n,LAMBDA(a,x,a+x*$C$1))` and
  `=BYROW(A1:B_n,LAMBDA(r,SUM(r)*$C$1))`. The timed run changes `$C$1`.
- `lambda-call` and `named-lambda`: one call per row,
  `=LAMBDA(x,s,x*s+1)(A1,$C$1)`, and the same LAMBDA through the defined name
  `Affine`, `=Affine(A1,$C$1)`. The timed run changes `$C$1`.
- `measure-pivot`: table `orders` with n rows (25 regions, 4 quarters) and a
  data-model pivot over it, regions down and quarters across, with two
  measures: `=SUM(orders[amount])/SUM(orders[qty])` and a region's share of
  its quarter through `CALCULATE(…,ALL(orders[region]))`. The timed run
  changes one order's amount, so every pivot cell updates.

On develop, every LAMBDA call copies the LAMBDA's formula tree with its
arguments put in, once per element for the helpers, and a pivot update
copies, for every cell, each measure's tree and the values of the columns it
reads. Their ratio limits are the 1.2 default until same-engine pairs
calibrate them.

A release capture, `bench:formula`, compares one fresh capture with the
committed `results/formula-results.json` on a quiet, pinned machine. It keeps
that absolute baseline for release evidence and writes the tracked file when
it passes. Its timing limits are `max(baseline × 1.25, baseline + 0.1 ms)` for
median and p95 rows at or above 1 ms, and `max(baseline × 1.25, baseline +
0.3 ms)` for sub-millisecond medians. Bytes may not grow. A capture compares
only the rows the baseline holds: the tracked baseline predates 0.8.0 and holds
the primary rows, so a resident capture's other rows have no baseline until
the next rebaseline.

#### Re-baselining after a release

Re-baseline the tracked file to a released engine with a paired A/A gate, not
with the single-capture tolerance above: after a harness, toolchain or machine
change the old baseline no longer reproduces even for its own engine, and on
the release machine two captures of one engine already differ by more than
1.25× on some row in most runs. From `bench/` in a develop checkout, with the
released tag built in a second checkout, on one benchmark slot:

```sh
bun src/formula-gate.ts --base <release-checkout> --candidate <release-checkout> \
  --output results/formula-rebaseline-gate.json
SHEETWRITE_BENCH_ENGINE_ROOT=<release-checkout> \
  bun run src/formula-bench.ts --rebaseline results/formula-rebaseline-gate.json
```

Run the second command through the release-capture runner above, inside
`src/capture-scope.ts --engine-root <release-checkout> --code-ref <tag>`. The
first command runs the engine against itself with the paired gate below (seven
AB/BA pairs, the calibrated per-row ratio limits, no byte growth). The second
refuses to run unless that report recomputes to a pass with both sides being
the engine it loads. It then records one full capture whose gate record names
the report and its SHA-256; reading the baseline checks that hash. Commit the
report and the baseline alone, with the reason and the drift against the old
baseline. A rebaseline changes no limit.

### Formula gate for changes on a shared machine

Before an engine change merges, compare its built engine with a base build.
Do not use the absolute release baseline for this: other work on a shared
machine can make an unchanged commit 1.3-2.8x slower than its quiet capture.
From the candidate checkout:

```sh
taskset -c <idle-core> bun bench/src/formula-gate.ts \
  --base <base-checkout> --output <gate-report.json>
```

`taskset -c <idle-core>` pins the run to one idle core on Linux; use the
equivalent on other systems, or drop it.

`--scenario resident|primary|cold-family` chooses what the gate compares
(default `resident`; see "Engine scenarios" above). The gate starts each
capture with `SHEETWRITE_BENCH_ENGINE` and the scenario's
`SHEETWRITE_ENGINE_FAMILIES`, so the families are chosen before the engine
loads, on either side. `cold-family` runs on the candidate only and needs no
`--base`:

```sh
bun bench/src/formula-gate.ts --scenario cold-family --output <cold-report.json>
```

The harness, its fixtures and their sampling always come from the checkout
that runs the gate. `--base` and `--candidate` (default: this checkout) only
supply built engine packages, `packages/wasm/pkg` and its loader, so any older
base works without this benchmark code. Build both engines first. The gate
therefore measures the engine only: changes to TypeScript callers in
`packages/core` are invisible to it. If a fixture calls a `CellStore` export
that an older base lacks, that row is reported as skipped on the base; any
other error fails the capture, and a row the candidate cannot run fails the
gate.

`cold-family` times each engine family arriving on demand, one fresh process
per case (`src/formula-cold-family.ts`), with no family loaded at start. A
formula case commits a formula that needs the family, reads the cell
(`#LOADING!`), then waits for `families.loadPending()` and the
`recalculateFamilies` it triggers, and reads the value again: the time runs
from the commit to the right value. Pivot tables, XLSX conversion and memory
state are calls outside a formula: the engine refuses them until their family
loads, so their case times the refused call, `families.load` and the call
again, as core does. Each case checks which families arrived (`array` and
`pivot` bring `lambda`) and compares the value with a fixed expected one;
a wrong value fails the gate. The `functions` family has no case: host
functions need core's call protocol.

Each capture is a fresh process that runs every full-matrix workload once as
an aggregated sample: three checked warm-up fixtures, then timed runs until
they add up to at least 50 ms, reported as the per-run mean. Edit workloads
restore their fixture, untimed, between runs; load and first-recalculation
workloads build a fresh fixture per run. The first and last runs are checked.
Allocation comes from the first run, so byte counters do not depend on how many
runs fit into 50 ms. Captures took 11 s each across four 7-pair gates (14
captures, about 2.6 minutes per gate) on the shared laptop; one capture during
heavier load took 60 s.

`unicode-text-date-edit` also warms up, unchecked, for at least one second
before its timed runs. On Linux, Bun's JavaScriptCore is still optimising its
engine code after the three warm-up fixtures: in a fresh process a run takes
4.5–4.8 ms for the first 50 ms and 1.6 ms after one second, so a 50 ms sample
measured how fast that code was compiled, not the engine.

`independent-first-recompute` at 10,000 formulas warms up the same way, for at
least 500 ms. It follows the 10,000-formula parse/load row, whose engine code is
still being compiled in the background on the pinned core; its runs take 7–10
ms until that finishes and 1.7–1.9 ms after, so a 50 ms sample measured when the
compiler finished. With synchronous compilation, or an idle pause before the
row, both engines start at steady speed and no wasm memory grows during it.

`independent-parse-load` at 10,000 formulas warms up for at least 2 seconds.
The row times `setFormula` calls, and JavaScriptCore compiles that code with
its optimizing tier in the background, on the same pinned core as the runs.
Until it finishes, a 10,000-formula load takes about 21 ms on Linux; after
it, about 10 ms. A fresh process gets there after 1–2 seconds of loads, and
three warm-up fixtures end well before that, so the row's ratio swung with
the compiler instead of the engine. The row measures the steady state: the
speed of loading formulas once the engine code is optimized, as in a page
that has loaded before. The 1,000-formula row keeps the default warm-up:
about one process in five runs it at about twice the time of the others,
even after 5 seconds of warm-up, so that mode is not tier-up. Its cause is
not known yet, and it widens that row's same-engine spread.

`linear-chain` at 8 formulas warms up for at least one second, for the same
reason as `diamond-edit`: it recalculates in a few microseconds right after
the 100,000-formula rows, so its 50 ms sample measured how far the compiler
had got with the code those rows made hot. Two engines that ran at 2.9–3.1 µs
per recalculation after the warm-up measured 1.35–1.46 apart without it
(#625).

The gate runs 7 pairs (`--pairs <n>` may add more, never fewer: the limits below
were measured at 7) in AB, BA, AB order, so machine drift affects both sides.
For each row it takes the median of the paired candidate/base ratios and
fails when it exceeds the row's ratio limit. There is no absolute floor:
aggregation makes microsecond rows measurable, so they are gated too. If any
row fails, the gate captures as many pairs again and judges every row on all
of them: a noisy window rarely repeats, a real slowdown does. A gate that
confirms therefore takes twice as long.

The limits come from 56 same-engine pairs from eight gates on a shared
20-thread laptop, in quiet and loaded windows. Each row's pair ratios were
resampled 20,000 times into seven-pair medians. The limit is
`1 + 1.2 × (q99.9 − 1)`, at least 1.15, rounded up to 0.05. A true slowdown
`r` can measure as low as `r × q0.1`, so a regression reliably fails only at
`limit / q0.1`, the minimum detectable ratio below; smaller slowdowns may pass.
The 1K and 10K load and first-recompute rows build a fresh store for every
run, so they are the noisiest; the 100K rows are the reliable load signal.

| Workload | Ratio limit | q99.9 | q0.1 | Minimum detectable ratio |
| --- | ---: | ---: | ---: | ---: |
| independent-parse-load/1000 | 1.55 | 1.429 | 0.740 | 2.10 |
| independent-first-recompute/1000 | 1.70 | 1.552 | 0.710 | 2.40 |
| independent-parse-load/10000 | 1.65 | 1.518 | 0.817 | 2.05 |
| independent-first-recompute/10000 | 1.30 | 1.247 | 0.908 | 1.45 |
| independent-parse-load/100000 | 1.20 | 1.166 | 0.945 | 1.30 |
| independent-first-recompute/100000 | 1.25 | 1.169 | 0.873 | 1.45 |
| linear-chain/8 | 1.45 | 1.358 | 0.711 | 2.05 |
| linear-chain/16 | 1.30 | 1.218 | 0.884 | 1.50 |
| linear-chain/32 | 1.30 | 1.225 | 0.909 | 1.45 |
| linear-chain/64 | 1.20 | 1.147 | 0.892 | 1.35 |
| wide-fan-out-edit/1000 | 1.25 | 1.191 | 0.905 | 1.40 |
| wide-fan-out-edit/100000 | 1.20 | 1.156 | 0.923 | 1.30 |
| diamond-edit/32 | 1.25 | 1.207 | 0.932 | 1.35 |
| shared-range-edit/1000 | 1.30 | 1.234 | 0.948 | 1.40 |
| distinct-range-edit/1000 | 1.30 | 1.244 | 0.925 | 1.45 |
| cross-sheet-range-edit/1000 | 1.30 | 1.220 | 0.937 | 1.40 |
| scalar-edit-affects-0/1000 | 1.35 | 1.280 | 0.857 | 1.60 |
| scalar-edit-affects-1/1 | 1.20 | 1.146 | 0.951 | 1.30 |
| scalar-edit-affects-1000/1000 | 1.25 | 1.170 | 0.976 | 1.30 |
| scalar-edit-affects-100000/100000 | 1.20 | 1.130 | 0.954 | 1.30 |
| formula-constant-edit/100000 | 1.25 | 1.180 | 0.913 | 1.40 |
| topology-remove-add/10000 | 1.20 | 1.161 | 0.965 | 1.25 |
| cycles/1000 | 1.25 | 1.177 | 0.977 | 1.30 |
| removed-sheet-ref/1000 | 1.30 | 1.212 | 0.871 | 1.50 |
| error-propagation/1000 | 1.20 | 1.146 | 0.953 | 1.30 |
| criteria-range-edit/100000 | 1.25 | 1.185 | 0.982 | 1.30 |
| lookup-range-edit/100000 | 1.20 | 1.140 | 0.926 | 1.30 |
| vlookup-many/1000 | 1.15 | 1.073 | 0.946 | 1.25 |
| vlookup-many-edit/1000 | 1.15 | 1.082 | 0.980 | 1.20 |
| vlookup-many-sorted/1000 | 1.15 | 1.060 | 0.964 | 1.20 |
| vlookup-many-sorted-edit/1000 | 1.20 | 1.154 | 0.926 | 1.30 |
| xlookup-many/1000 | 1.20 | 1.158 | 0.948 | 1.30 |
| xlookup-many-edit/1000 | 1.25 | 1.173 | 0.936 | 1.35 |
| xlookup-many-sorted/1000 | 1.20 | 1.145 | 0.959 | 1.30 |
| xlookup-many-sorted-edit/1000 | 1.20 | 1.158 | 0.937 | 1.30 |
| text-lookup-many/1000 | 1.20 | 1.161 | 0.922 | 1.35 |
| text-lookup-many-edit/1000 | 1.15 | 1.105 | 0.958 | 1.25 |
| text-lookup-many-sorted/1000 | 1.20 | 1.153 | 0.940 | 1.30 |
| text-lookup-many-sorted-edit/1000 | 1.20 | 1.151 | 0.949 | 1.30 |
| spill-filter-resize/100000 | 1.15 | 1.065 | 0.946 | 1.25 |
| sumproduct-vector-edit/100000 | 1.15 | 1.082 | 0.932 | 1.25 |
| sumproduct-matrix-edit/100000 | 1.15 | 1.046 | 0.957 | 1.25 |
| criteria-multi-range-edit/100000 | 1.15 | 1.063 | 0.939 | 1.25 |
| sum-multi-range/100000 | 1.15 | 1.081 | 0.959 | 1.20 |
| sumifs-3-criteria/100000 | 1.15 | 1.076 | 0.957 | 1.25 |
| countif-100k/100000 | 1.15 | 1.066 | 0.943 | 1.25 |
| unicode-text-date-edit/1000 | 1.15 | 1.050 | 0.944 | 1.25 |
| percentile-covariance/100000 | 1.15 | 1.078 | 0.926 | 1.25 |
| let-reuse-edit/100000 | 1.15 | 1.086 | 0.902 | 1.30 |
| let-repeat/100000 | 1.20 | 1.158 | 0.892 | 1.35 |
| iterative-finance/1000 | 1.15 | 1.064 | 0.910 | 1.30 |
| incremental-dependency-closure-edit/100000 | 1.15 | 1.111 | 0.940 | 1.25 |
| spill-sequence-admission/100000 | 1.15 | 1.110 | 0.917 | 1.30 |

Recalibrate these limits when the matrix, the sampling or the default pair
count changes, from fresh same-engine pairs that are not the acceptance runs.

Retained bytes, peak transient bytes, transient allocation counts, and the
isolated WASM deltas are nearly deterministic: one row differed by 105 B in one
of 14 same-engine captures. The gate compares the middle candidate capture with
the middle base capture, so growth that appears in most captures fails even
at one byte. A reviewed trade-off may pass `--accept-bytes <file>` for that
exact candidate engine:

```json
{
  "candidateEngineDigest": "<engineDigest from the candidate captures>",
  "rows": [
    {
      "key": "workload=vlookup-many;size=1000.allocation.retainedBytes",
      "maximum": 520000,
      "reason": "lookup cache: +8 B per formula; paired median -20%"
    }
  ]
}
```

The gate accepts only the listed rows, prints each accepted row and reason, and
rejects a file for another engine build or a row that no longer grows. Once the
change merges, the next base includes the new bytes, so the file lapses.

On a shared machine, pin both sides of a comparison to the same idle core.
Never run two comparisons on that core at once, and never run a capture while a
build is using it.

Latest checked capture: `bench:formula:smoke` at
`2026-07-13T08:56:07Z`, core commit `844da4e`, Bun 1.3.14, linux/x64,
12th Gen Intel Core i9-12900H (14 cores / 20 logical CPUs). Times are local-run
regression evidence, not cross-machine latency guarantees:

| 100K-formula workload | median ms | p95 ms |
| --- | ---: | ---: |
| parse/load | 75.58 | 87.92 |
| first recompute | 172.71 | 227.22 |
| fan-out edit | 136.17 | 146.28 |
| scalar edit affecting 100K | 114.65 | 123.81 |
| criteria range edit | 5.59 | 5.75 |
| lookup range edit | 6.18 | 6.71 |

Isolated WASM growth was 0.88 MiB (1K), 7.31 MiB (10K), and 62.00 MiB
(100K). The capture passed the declared gates. Raw samples, means, deviations,
and gate metadata remain in `results/formula-results.json`; the generated
`results/formula-results.md` is the matching human-readable report.

### Engine reader gate

`src/reader-gate.ts` compares the `CellStore` readers of two built engines:
window projection (`getWindow`, `getWindowRows`, with and without
conditional rules), column queries (aggregate, sort, filter, search, distinct
values, data edges), batched cell reads (`getCell`, `cellSnapshots`,
`captureRange`, `persistedCellData`, `rangeStyleIds`) and formula range
readers (ten families of eight formulas over ~100k-row ranges, recomputed after
an edit). `src/reader-bench.ts` holds the 40 readers and their deterministic
100,000-row fixtures. As with the formula gate, the harness always comes from
the checkout that runs the gate; `--base` and `--candidate` (default: this
checkout) only supply a built `packages/wasm/pkg`, so a 0.5.x base works
without this benchmark code.

`getWindow 1000x8 formula rule` exists because the other conditional window
readers apply one formula rule to one column, so the gate barely exercised
formula rules. Here one formula rule covers all eight columns, so every visible
cell evaluates it. Measured on develop before this reader existed, a formula
rule added 778 instructions and 2 heap allocations per visible cell to a
window read that otherwise took 373 instructions per cell.

Build a 0.5.x base once, in its own worktree (48b137c8 is the v0.5.4 release
commit):

```sh
git worktree add --detach <base-checkout> 48b137c8
cd <base-checkout> && bun install && bun run build:wasm
```

Build the candidate's engine the same way (`bun run build:wasm`), then, from
the candidate checkout:

```sh
taskset -c <idle-core> bun bench/src/reader-gate.ts \
  --base <base-checkout> --output <reader-report.json>
```

`taskset -c <idle-core>` pins the gate and every harness process it starts to
one idle core on Linux; use the equivalent on other systems, or drop it. The
gate does no pinning of its own. `bun run reader:gate --base <base-checkout>`
from `bench/` runs the same command unpinned. `READER_CASES=<regex>` narrows
both sides to the matching readers when attributing one regression.

The gate first calibrates each reader on both engines and runs both at the
larger loop count, so every sample on either side does identical work. The
calibration aims each sample at 120 ms but does not guarantee it: a reader
whose first calls run slower than later ones can sample shorter (AVG D has
sampled at 41 ms). It then runs `--pairs` pairs (default and minimum: 8) in
ABBA order: even pairs run the base first, odd pairs the candidate. Each side
of a pair is a fresh process that builds the fixtures untimed, checks that
every formula computed a number, then runs one warm-up and five timed samples
per reader; its median sample is that side's time. The paired ratio is
candidate / base, and each reader reports the median of its paired ratios.

After its timed samples, each side calls every reader for up to four more
iterations, untimed, and hashes the full results: window bytes and strings,
whole sort orders, every filter and search index, distinct values, `getCell`
kinds, numbers and text, snapshot contents, persisted cell data and style ids.
Numbers hash their IEEE bits, so NaN and the infinities count. Both engines
must produce the same digest in every pair. Rebuilding either engine during a
gate fails it; the engine hash covers the `.wasm` module and every `.js` glue
file in `packages/wasm/pkg`.

A reader fails when its digests differ in any pair (the readers disagree), or
when its median paired ratio exceeds its limit. No single pair can excuse a
high median, so more pairs only make the median steadier and never loosen the
gate. The gate exits non-zero when any reader fails.

The limits live in
[`results/reader-noise-floor.json`](./results/reader-noise-floor.json):

```json
{
  "measuredAt": "<ISO timestamp of the A/A run>",
  "source": { "sha": "<commit>", "engineSha256": "<engine hash>", "cpus": "8" },
  "gatePairs": 8,
  "rows": {
    "getWindow 40x8": { "aaRatios": [0.98, 1.03, "... one per A/A pair"], "limit": 1.06 }
  }
}
```

Every harness reader needs a row and unknown rows are rejected. A row keeps
every A/A pair ratio, at least 24 of them. Its limit resamples those ratios
20,000 times into 8-pair medians, the statistic the gate judges, with a fixed
seed; takes the 99.9th percentile; widens its excess over 1 by 1.2, as the
formula gate does; and rounds up to 0.01, never below 1. The loader recomputes
every limit, so a loosened row does not load. With 24 or more A/A pairs one
slow A/A pair cannot set a limit alone. To refresh the floor after a harness
or sampling change, run an A/A gate of one checkout against itself on the
bench slot, then convert its report:

```sh
taskset -c <idle-core> bun bench/src/reader-gate.ts \
  --base <base-checkout> --candidate <base-checkout> --pairs 24 --output <aa-report.json>
bun bench/src/reader-gate.ts --write-floor <aa-report.json>
```

An A/A run (`--base` and `--candidate` resolve to the same checkout) needs no
floor and reports no verdict. `--write-floor` accepts only such a report: one
commit and one engine hash on both sides, no verdict, and no `READER_CASES`
filter. The floor records that commit, engine hash and the CPUs the run was
pinned to.

[`results/reader-baseline-0.5.x.json`](./results/reader-baseline-0.5.x.json)
is the gate report of the reviewed tip against the immutable 0.5.x baseline.
The gate checks that `--base` names that report's base commit. It then
measures fresh paired ratios against that build and gates all selected
readers with their A/A limits. It prints the reference ratios for context but
never compares historical absolute milliseconds: those move with machine load.
Because the base stays at 0.5.x, the gate catches a reader that falls behind
0.5.x, not one that loses a speedup this branch gained over it.

`--output` writes `{ meta, summary, verdict }`: `meta` holds the start time,
both commits, both engine SHA-256s, the CPUs the gate may run on (the bench
slot under `taskset`), Bun version, pair count, order, reader filter,
calibrations and loop counts; `summary` holds one row per reader with base
and candidate median ms, median/min/max paired ratio, candidate-slower pairs,
digest agreement and every pair's samples; `verdict` is `null` for an A/A
run.

### Honest asymmetries (declared, not hidden)

- **Sheetwrite** keeps all cell data in **WASM linear memory** (a Rust columnar
  store) and, headless, does **no painting**. Its JS-side retained state is
  `O(columns + unique styles + active view)`, never `O(cells)`.
- **Handsontable** keeps data in **JS arrays coupled to a DOM view**. Its edit
  loop is bracketed by `suspendRender`/`resumeRender` to isolate the data path
  (it otherwise repaints on every edit), and it has **no native column
  aggregate**, so the sum is computed in idiomatic plain JS over its source
  array. Both facts are reported in the results.
- **Memory** is sampled in **isolated subprocesses** so each figure reflects a
  clean process. For Sheetwrite the meaningful figure is the **WASM
  `memory.buffer` byteLength delta** (exact); Bun's `process.heapUsed` conflates
  the WASM `ArrayBuffer` with the JS heap and is *not* used. Handsontable's
  representative memory is captured in the browser bench — its headless heap is
  dominated by the non-virtualized all-rows DOM and is not comparable.

### Render bench scenarios — adapted from Handsontable's own suite

The browser bench adapts the four scenario families in Handsontable's official
performance suite, [`handsontable/performance-lab`](https://github.com/handsontable/performance-lab)
(`master`), but uses Sheetwrite's versioned auditable protocol. Each measured
sample repeats one logical action until its aggregate measured duration reaches
at least 100 ms. Five warm-up aggregates run first and are excluded. With one,
the scenario that ran first in a page was still on code the browser had not
finished optimizing, and a version comparison of a row moved with its place in
the page (1.16× to 1.51× for edit-open); with five it moves much less (1.13× to
1.21×).
Every measured sample is retained, and median, linearly interpolated p95, and
MAD use all valid samples.

| Adapted spec | What we mirror |
|---|---|
| [`test/spec/view-scrolling.spec.js`](https://github.com/handsontable/performance-lab/blob/master/test/spec/view-scrolling.spec.js) | scroll the master viewport by `SCROLL_STEP = 50px` repeatedly (down from top-left, down from middle, right from top-left); per-operation timing plus logical scroll checkpoints |
| [`test/spec/editing.spec.js`](https://github.com/handsontable/performance-lab/blob/master/test/spec/editing.spec.js) | select + scroll a cell into view at top-left / middle / bottom-right, then open the editor (edit-open latency) and commit (edit-commit latency) |
| [`test/spec/altering.spec.js`](https://github.com/handsontable/performance-lab/blob/master/test/spec/altering.spec.js) | insert / remove 5 rows at the top |
| [`test/spec/arrow-keys-navigation.spec.js`](https://github.com/handsontable/performance-lab/blob/master/test/spec/arrow-keys-navigation.spec.js) | move the selection one cell (arrow-down from top-left, arrow-right from middle) |

Sheetwrite's viewport is driven via its `.sheetwrite-scroller` element and its
keyboard path (`Enter` → editor, arrows → navigation, `applyTransaction` with
`addRows`/`removeRows` → altering); Handsontable uses `.ht_master .wtHolder`,
`getActiveEditor()`, `alter()`, and its selection API. Scroll samples force each
engine's paint inside the timed operation (`grid.refresh()` / `hot.render()`), so
deferred work cannot make event dispatch look like a completed frame. The untimed
setup before each scroll step leaves a presented frame, as a frame between two
scroll events would: Sheetwrite's canvas is rasterized (copied into a one-pixel
canvas) and Handsontable's DOM laid out. Without that, a step that reads the
canvas, such as a scroll blit, would also pay for rasterizing the setup frame.
Each engine runs in a separate fresh Chromium process with the same deterministic
dataset, columns, 640×480 stage, scenario actions, correctness checkpoints, and
virtualization.

### Current benchmark scope and missing coverage

The render benchmark mounts Sheetwrite through `@sheetwrite/core`'s direct
`createGrid(...)` path. That is the right engine baseline: it measures the
canvas renderer, store reads, editing path, row altering, and keyboard navigation
without framework noise.

It does **not** currently measure framework adapter overhead. React, Vue, and
Svelte wrappers do not render cells — cells are still painted by canvas — so the
expected overhead is around mount/unmount, event forwarding, parent re-renders,
and app-side `onGridChange` work rather than per-cell rendering. A separate adapter
benchmark should cover:

- vanilla `createGrid` vs. React, Vue, and Svelte `<SheetwriteGrid>` mount time;
- first paint after framework mount;
- parent re-render with a stable `workbook` identity;
- `onGridChange` callback latency with and without app state updates;
- unmount/remount cost.

The current benchmark also excludes validation-enabled edit workloads,
network/API submission, durable retry, and conflict-resolution UX. Core
validation can be benchmarked separately; transport and conflict policy belong
in an application benchmark.

### How to run

```sh
# Headless data-layer benchmark — prints a Markdown report and writes
# results/data-results.{md,json}
bun run bench:data

# Build the supported WASM loader and core package once from a clean checkout:
bun run bench:render:prepare

# Full counterbalanced browser run; writes results/render-results.{json,md}:
bun run bench:render

# Isolated engine smokes:
bun run bench:render:smoke -- --engine sheetwrite
bun run bench:render:smoke -- --engine handsontable

# Only some scenarios of a set, for example the wrapped Unicode paint rows:
bun run bench:render:diagnostic -- --scenarios wrap-unicode.paint.200,wrap-unicode.paint.20000

# Fail-closed schema, completeness, and byte-stable Markdown validation:
bun run bench:render:validate

# Core write-path evidence (packed block writes, CSV import, large restore,
# paged residency); writes results/core-paths-results.json
bun run bench:core-paths
```

Other entries in `bench/package.json`, run from `bench/` with `bun run <entry>`:

| Entry | What it runs |
| --- | --- |
| `bench:range`, `bench:range:smoke` | Range operations (such as exact auto-fit) at 10k–1M rows (`src/range-bench.ts`) |
| `bench:paged:smoke` | Smoke matrix of the paged capture (`src/paged-bench.ts`) |
| `bench:paged-storage` | Paged storage: local edits, their acknowledgement, clean-page eviction and range reads through formulas (`src/paged-storage-bench.ts`) |
| `bench:windows` | Window ownership: scroll and off-screen edits against the painted window (`src/window-ownership-bench.ts`) |
| `bench:epochs` | Edit-to-paint cost for changes that may or may not reach the painted window (`src/epoch-split-bench.ts`) |
| `bench:sync-queue-depth` | Offline sync queue depth through a mounted grid and a sync coordinator, and acknowledgement drain of a queue that deep, in order and pair-swapped (`src/sync-queue-depth-bench.ts`) |
| `bench:prefetch` | Data-source prefetch bands and their memory (`src/datasource-prefetch-bench.ts`) |
| `bench:billion-cell` | Billion-cell workbook startup metadata (`src/billion-cell-bench.ts`) |
| `bench:panel-read` | Panel reads of a large range: pivot field list, slicer values and Insert › Chart inference; cell edits with the pivot field list closed and open (`src/panel-read-bench.ts`) |
| `bench:view-index` | Packed view-row index against a map baseline (`src/view-index-bench.ts`) |
| `bench:resource`, `bench:resource:smoke` | Ingest memory and string-pool resources at 1M rows (`src/resource-bench.ts`) |
| `bench:streaming-memory` | XLSX buffered and streaming memory, baseline and candidate interleaved in fresh processes (`src/streaming-memory-bench.ts`) |
| `bench:data:smoke`, `bench:core-paths:smoke`, `bench:xlsx:smoke` | Smoke matrices of `bench:data`, `bench:core-paths` and `bench:xlsx` |
| `test:gates` | The bench package tests (`bun test test`) |

The Performance pages in `docs/src/content/docs/performance/` publish every
artifact above. `bench:release` captures render-scale, the interaction
evidence, paged storage, data, core paths, chart tracking, pivot, formula,
formula engines, matched engines, and XLSX, then records the render regression
baseline last. Every capture stamps its artifact with the commit, tree state,
and timestamp. For release comparison evidence, run every benchmark through the
machine's benchmark runner, one capture at a time in its own memory scope.
Non-formula suites use CPU 4. Formula, formula-engines and formula-matched
use the full available mask `0-19` under exclusive quiet-machine isolation,
with matching effective affinity on both versions. Builds and tests use the
machine's build runner. Capture the previous release and the candidate afresh
with the same pinned toolchain and `BENCH_MEMORY_MAX=8G`. Old committed results
are history only, never comparison inputs.

```sh
# Build first: every capture needs the built packages and WASM binaries.
bun run build:packages

# Then, from bench/, with the prepared XLSX comparison checkout:
bun run bench:release --xlsx-baseline-root /path/to/sheetwrite-xlsx-baseline
```

`bench:release` refuses a dirty tree, runs the captures in page order, stops at
the first failure, and rejects an artifact that does not stamp the current
clean commit. The XLSX capture compares the current tree against the
pre-0.5.0 codec, so the run needs a prepared checkout of that commit
(`git worktree add ../sheetwrite-xlsx-baseline 87fadb72`, then
`bun install --frozen-lockfile && bun run build:packages` inside it) passed as
`--xlsx-baseline-root <checkout path>`. `bench:release:smoke`
rehearses the same order with the smoke
matrices of the suites that have one, writing to `results/smoke/` (ignored by
git) so a rehearsal never overwrites published evidence. Regenerate the page
after a release capture with `bun run docs:generate`.

On the release machine, give each suite a fresh scope and record its cap
and the parent slice's high counter. For example, from `bench/`:

```sh
BENCH_MEMORY_MAX=8G <bench-runner> --slot 4 \
  bun src/capture-scope.ts --label data \
  --output results/capture-runs/data.json \
  --harness-patch patches/data-gc-054.patch -- bun run bench:data
```

The recorder requires a clean source tree. It checks the actual scope cap
with `systemctl`, then reads `sheetwrite-heavy.slice`'s high counter before
and after the suite. A changed counter rejects the timings. Each complete
record includes both counters, cap proof, memory peak, commit, machine,
toolchain, command and observed effective CPU affinity. `cpuSlot` is the
reservation, not an override of that effective mask. Legacy records without
an explicit override can use their recorded slot mask. The comparison rejects
a same-suite affinity mismatch; different suites need not share one mask.

The machine in a record, and in the analytics, chart-tracking, pivot and
panel-read artifacts, is a label such as `linux-i9-12900h` or `mac-m5-pro`,
built from the platform and CPU model (`src/machine-label.ts`), never the host
name: these files are committed. Set `SHEETWRITE_BENCH_MACHINE` to choose the
label. The comparison requires one label across every record, so set it on all
of a release's captures or on none.

Use the same recorder and cap for the fresh checkout of the previous release.
Its engine capture (formula) measures that release's engine under the
candidate's core and harness: run it from
this checkout with `SHEETWRITE_BENCH_ENGINE_ROOT` set to the built previous
release checkout and `SHEETWRITE_BENCH_BASELINE_VERSION` set to its version.
The capture then checks that the engine packages there have that version,
records a baseline context labelled
`<version> engine (WASM) under <major.minor> core and harness`, and refuses a
root that holds the current WASM. Without `SHEETWRITE_BENCH_BASELINE_VERSION`
the root is only another engine checkout, as on either side of the paired
formula gate, and the capture records no baseline context.

Copy the previous release's complete results and records to
`results/releases/<version>/`. The recorded
`results/release-capture-metadata.json` names the captured release in its
protocol (`sheetwrite-<release>-capture-metadata-v1`), the immutable
measurement commit, baseline commit and method notes. The comparison validates
every receipt against those commits and separately records its own newer
generator commit:

```sh
bun src/release-comparison.ts --baseline-results-dir results/releases/<version> \
  --output results/release-comparison.json
```

A capture can write over a committed file, as the formula suite in output mode
writes over the formula gate baseline. Move such an artifact after the capture,
restore the committed file, and name the move in the metadata's
`relocatedArtifacts` (artifact name to a path relative to the results
directory). The comparison reads the moved file and checks it against the
unchanged scope receipt.

The comparison reads the baseline release from the context label of its engine
captures, which must all name the same release. `--base-ref` labels the
baseline in the output and defaults to `release/version-<version>`.
Comparison refuses stale commits, missing suites, wrong caps, and records
that report throttling. A suite with no scope receipt in the baseline result
set is new in the candidate and is reported as a new-only measurement; a
baseline artifact without its receipt is rejected.

`bun run docs:generate` names both releases on the release comparison page
from this artifact: the captured release from the capture metadata protocol and
the baseline from the suites' comparison labels. It rejects an artifact whose
labels name more than one baseline or another release line.

### Results on another machine

The Linux release machine's captures in `results/` are the published evidence.
The Performance pages also show a Mac section, captured from the same release:

```sh
# A clean checkout of the release, and of the XLSX baseline, each with packages built:
git worktree add ../sheetwrite-v0.6.0 v0.6.0
(cd ../sheetwrite-v0.6.0 && bun install --frozen-lockfile && bun run build:packages)

# From bench/ of this tree, on an otherwise idle Mac:
bun run bench:release:machine -- --machine mac --release 0.6.0 \
  --checkout ../../sheetwrite-v0.6.0 \
  --xlsx-baseline-root ../../sheetwrite-xlsx-baseline
```

Each suite runs that release's own benchmark script inside the checkout, so the
timings measure what the release shipped. The formula suite runs in output
mode, because `bench:formula` holds a capture to the release machine's
baseline. Artifacts that stamp the release commit are copied to
`results/machines/mac/`, beside `capture.json`, which records the release,
commit, command, machine and each artifact's capture time, and names any suite
that did not complete. `--suites core-paths,formula` reruns only those suites.
The pages give each machine its own group and axis and never compare them.

### The next engine against the last release

The Formula engine page compares the formula engine on develop with the last
release, per machine:

```sh
# Clean checkouts of the release and of develop, each with packages built.
# From bench/ of this tree, on an otherwise idle machine, on every CPU:
bun run bench:engine-comparison -- --base 0.6.0 \
  --base-checkout <v0.6.0 checkout> --candidate-checkout <develop checkout>
```

The base and candidate captures run develop's formula benchmark, one after the
other, so both engines share the harness and the CPUs. A third, control capture
runs the release's own benchmark on its own engine in the same window; the page
sets it beside the release capture, to say how much of any difference in
absolute time is the machine on the day. The captures and `capture.json`, which
records both commits, the command, the CPUs, the power profile and the times,
go to `results/engine-comparison/<linux|darwin>/`. A machine without that
directory reads "pending" on the page.

### Releases against each other

The upgrade guide's table "How 0.7.0 compares with 0.5.4 and 0.6.1" comes from
`src/version-comparison.ts`. It runs one workload against each release's
published packages, so every version is measured the way an app installs it:

```sh
# One empty folder per version with @sheetwrite/core, wasm and xlsx, and
# formulas before 0.8.0:
mkdir v0.5.4 && (cd v0.5.4 && echo '{"type":"module"}' > package.json && \
  npm install @sheetwrite/core@0.5.4 @sheetwrite/wasm@0.5.4 \
  @sheetwrite/formulas@0.5.4 @sheetwrite/xlsx@0.5.4)
# The same for 0.6.1. For an unpublished commit, build its packages, run
# `bun pm pack` in packages/{wasm,core,xlsx} and install the tarballs.
# From 0.8.0 the default engine is the primary module (the script runs it with
# SHEETWRITE_ENGINE_FAMILIES=lazy) and the full engine is every family.

# On an otherwise idle machine (Linux: `<bench-run> --exclusive taskset -c 0-19`;
# Mac: `<mac-quiet> <name>`, the Mac timing lock):
bun run bench:version-comparison -- run --machine Linux --rounds 8 \
  --version 0.5.4=v0.5.4 --version 0.6.1=v0.6.1 --version 0.7.0=v0.7.0 \
  --commit 0.7.0=<sha> --output linux.json
bun run bench:version-comparison -- report --input linux.json --input mac.json \
  --output table.md
```

The script imports nothing from this repository, so it can be copied next to
the version folders. The only per-version code is the setup call:
`initSheetwrite(undefined, engine)` plus `registerXlsxBackends()` before 0.7.0,
`initSheetwrite({ engine, addons: [xlsxAddon()] })` from 0.7.0. Each round runs
every version and engine in a fresh process, ABC in even rounds and CBA in odd
ones; the tables use medians over rounds, and the artifact states the A/A
spread (median of the ABC rounds against median of the CBA rounds). Results go
to `results/version-comparison/`.

### Chart tracking and pivot evidence

`bench:charts` writes `results/chart-tracking-results.json`. Its full matrix
uses 200, 2,000, and 20,000 charts, at most 100 per owner sheet, sourcing
distinct two-cell rows in one contiguous region of the data sheet. The no-chart
control has the same sheets and data as its corresponding literal-source
workbook. All no-chart controls run first, then every literal-source row,
then every formula-source row: formula rows resolve hundreds of charts per
commit and leave that path warmed up for whatever runs after them, so the
literal rows (the control for chart work) never follow them. `--source
literal` or `--source formula` runs one source in its own process. Each
measured operation is one committed cell edit, not an amortized batch. Median and p95 summarize 101 samples after up to 7,000 warmup commits per
row, capped at 5 seconds of warm-up (rows record `warmupCommits`). On develop a
literal commit is still 1.3-1.7 times its later time after 1,000 commits and
stays within 5% of it from 3,800-6,800 commits, depending on the row, on both
machines; a row whose commit resolves thousands of charts warms its paths far
sooner and stops at the time cap.
Initial index construction and correctness assertions are untimed.

Literal-source outside edits must emit no event and perform no view
resolution; inside edits must name exactly the one matching chart.
The listener records chart identities and event time only. View resolution
runs after the commit timer stops and is timed on its own as `resolveMs`: one
`resolveChartView` per chart the commit named, as a consumer refreshing every
named chart would. Commit plus resolution is the cost an edit has for a
consumer that redraws each named chart. Inside edits change the literal second
cell of chart 0's source. In the formula case, its first cell reads that
second cell, so the formula stays in place and the index is not rebuilt.
Outside edits change a literal after the source region. A formula-replacement
edit, which rebuilds the chart index, is not measured in 0.6. The formula rows
are named `literal-dependency-edit`. The engine reports half-open rectangles of
formulas selected by the recompute pass and of changed spill and pivot cells;
the tracker queries the same source index with them. An outside edit therefore
names no formula chart, and an inside edit names chart 0. A recomputed formula
whose value stayed equal can still name its chart. Custom stores, disabled
tracking and a full 4,096-rectangle engine report keep the conservative
all-chart refresh. `requiredCharts` is the minimum correct set; for paired
comparisons with a conservative base, `expectedCharts` and
`resolutionsPerCommit` are the median charts actually named. Every sample
checks event count, required and permitted identities, duplicates and
resolution count.

Cold rows time the first commit after load plus resolving the charts it
names, for inside and outside edits at 2,000 and 20,000 charts and each
selected source. Every sample is a fresh process (`--cold-sample`), 21 per
row, so a first-use cost that warm rows amortize away stays visible. A cold
sample waits one second after load, because the engine's WebAssembly is still
compiling on background threads right after load and a commit inside that
window measured the race with the compiler. Every row (warm or cold) starts
after a full garbage collection of its fixture's setup.

Smoke admits both full-size 20,000-chart fixtures before it records the
200-chart timing rows, with five samples and two warmups. Setup transactions
use the core operation limit and check the encoded byte limit. This makes a
large-fixture admission failure stop rehearsal before the release run.

`bench:pivot` writes `results/pivot-results.json`, using the existing
100,000-row, three-row-field, one-column-field SUM/AVERAGE and MAX matrix.
It retains the 100× full-build-versus-incremental-edit gate for ordinary
edits, donor-key edits, and MAX-extreme edits. It has no reduced smoke
matrix and is re-measured by the full release capture.

Render captures retain structured failures, but only Handsontable's million-row
`altering.insert-5-rows-top` and `altering.remove-5-rows-top` RangeErrors with
`Maximum call stack size exceeded` are allowed to complete the capture. These
same comparison-engine overflows occurred in 0.4.0; every other failed cell,
including every Sheetwrite failure, still fails the run.

The core-paths cold Node metric imports core before timing and measures
`initSheetwrite()` through construction of the first store, rather than the
published WASM singleton's `load()`. Core-backed memory probes observe core's
own engine instance; raw formula-engine probes continue to observe their own
published singleton.

The core-paths rows `row-resize-100`, `row-resize-100k` and `row-resize-1m`
drag the first row's border down twenty pixels through pointer events on a
mounted grid of 100, 100,000 and 1,000,000 rows. The timed run is the whole
drag: twenty previews and the commit on release. Variants time the undo of
that commit and the same drag ended by `pointercancel`. Garbage is collected
before each of the three, so each pays only for its own allocations. Each
commit is the sheet's first height override. The
`rowIndexBytesAfterFirstResize` counter is the backing store of a row index
of that size after one resized row. Smoke runs use the same sheets with fewer
samples.

The performance showcase reads `results/paged-results.json` and
`results/interaction-results.json`. `bench:paged` writes the paged capture;
`bench:interaction` measures the current values of the four interaction metrics
on the current build — packed inverse-index lookup latency, inverse-index
backing bytes, retained bytes after 100 distant edits, and the cold-route long
task owned by Sheetwrite — with raw samples, their summary, and the runner.
Those four metrics are held to the absolute release ceilings recorded in
`src/interaction-gate.ts`, not to a comparison with another build: the version 1
artifact was a one-off before/after pair, and a release cannot re-measure a
baseline build. `bench:release` refreshes both captures, and
`bench:interaction:smoke` rehearses the interaction one.

`bench:interaction-sessions` supplements that browser capture with synchronous
Grid-interface timings under happy-dom: row and column resize with twenty move
events followed by release, editor open/commit, pointer selection, and two
untouched controls (one hundred cell-input reads and a column aggregate).
It reports eleven raw samples in milliseconds per operation after three discarded
warmups. Each sample runs two thousand resize/edit operations, ten thousand
selection/read operations, or two hundred thousand aggregates. Garbage collection
and fixture restoration are outside the timed interval; resize includes admission
and history, but not undo. Longer samples keep sub-millisecond paths from turning
process startup and scheduling noise into an apparent regression.
These are imperative-path timings, not browser paint or input-to-frame latency.
For comparisons, build each checkout's packages first. Run five A/A ABBA control
rounds with the same baseline in both slots, then five actual ABBA rounds on the
same CPU under an exclusive lock. Compare medians of the per-round medians and
retain every raw round. A broad noise band makes a changed-path comparison
inconclusive; it does not excuse a slower result. Leave fifteen seconds between
locked commands so other checkouts can acquire the shared lock.

```sh
taskset -c <idle-core> bun run bench:interaction-sessions
```

`bench:forced-layout` counts forced style and layout in Chromium, which happy-dom
cannot. A forced recalculation is an `UpdateLayoutTree` or `Layout` trace event
that runs inside script: script read a style or a geometry while the DOM had
writes the browser had not applied yet. The browser's own update before it
paints a frame is not forced. Each action runs on a 100,000-row grid in a fresh
page. Five are input followed by the two frames that paint it: a scroll step of
three rows (the painted window moves), an arrow key, opening the cell editor,
an edit commit (open, type, Enter), and a scroll step while the editor is open.
Three repeat the render benchmark's timed loop, where `grid.refresh()` paints
and the steps run back to back with no frame between them: scroll, arrow key
and edit commit. Two User Timing marks bracket each step; ten warm-up steps run
first. The table gives, per action, the median forced styles and layouts per
step, the nodes they touched (elements restyled plus layout objects laid out,
as the trace reports them), the most nodes in any step, the median forced time,
the frame's own style and layout time, and the script time. The run fails when
the forced recalculations of one step touch more nodes than the action's
ceiling in `src/forced-layout-bench.ts`; node counts do not depend on the
machine's speed.

```sh
bun run bench:forced-layout -- --runs 3 --steps 40 --output forced-layout.json
```

A change to a harness source file, to the sampling flags, or to the protocol
version invalidates the committed render baseline: `bench:check` compares the
harness hashes, the declared sampling, and the runner (OS, CPU, Bun, Node,
Chromium, power mode, concurrency) of the fresh capture against
`results/render-baseline.json` and fails closed on any mismatch. `bench:release`
therefore ends by re-recording it on the frozen harness: ten controlled rounds
into `results/render-baseline-raw.json`, then the promotion of that raw artifact
over the committed baseline. Commit both in the release change; the promotion
diff is baseline-only and reviewable on its own.

### Charts, pivots and dashboards in Chromium

`bench:analytics` (`src/analytics-bench.ts`) times what a user waits for after
an action on a chart, a pivot or a dashboard, in Chromium with every engine family preloaded
and the charts add-on. Each scenario runs in a fresh browser per run
(`--runs`, default 3). A sample is the action plus the callbacks of the frames
after it, each up to a forced layout; idle time between frames is not
counted. The page reports to the driver through a Playwright binding, so no
locator polls run in the timed frames. `--profile <dir>` writes a V8 CPU
profile per run, and `--readable` serves the page unminified so profiles keep
their function names; time only minified pages.

| Scenario | Action |
|---|---|
| `chart-edit-line`, `chart-edit-column` | Edit one source cell of a line chart (4 series) or a column chart (3 series) over 20,000 rows. |
| `chart-filter-line` | Filter the chart's source column, then clear the filter. The chart must keep its drawing (`redrawn` 0). |
| `scroll-charts` | Scroll a sheet with 10 charts by 120 px. No chart may draw again; `--param charts=0` is the control. |
| `dashboard-showcase-first` | Start the dashboards showcase as its page does. |
| `dashboard-model-first` | Create the grid of 100,000 orders and open its dashboard: 3 KPI cards (a sum, a ratio, a share of all regions), a slicer, a PivotChart and a data-model pivot. `ordersOnlyMedianMs` is the orders sheet alone. |
| `dashboard-model-edit` | Edit one order while the dashboard shows. |
| `dashboard-model-slicer` | Click a region on the slicer. |

For an A/B comparison, run each side from its own checkout with built
packages, in fresh processes on one `bench-run --slot`, in ABBA and BAAB
rounds, and report the A/A spread of the two A runs of each round.

### Fail-closed gate policy

Ordinary CI runs the deterministic gate, not a timing comparison:

```sh
# Runs exact data, paged, formula, and Sheetwrite-renderer smoke matrices.
# Raw stdout/stderr/JSON/Markdown evidence is retained under
# ../test-results/performance-gates/ and uploaded when CI fails.
bun run bench:verify

# Focused schema, completeness, statistics, CLI, and artifact tests:
bun test test
```

Each family has distinct versioned full and smoke matrix identifiers
(`data-*-v1`, `paged-*-v1`, `formula-*-v1`, and `render-*-v1`). A smoke result
cannot satisfy a full validator. The validators reject missing, duplicate,
unexpected, failed, empty-sample, malformed, stale-protocol, and non-finite
records before applying broad time or resource ceilings. Formula full mode
requires all declared 100K parse, recompute, criteria, lookup, and isolated
memory cells. Comparative renderer evidence requires complete successful cells
for both engines; a competitor crash is structured failure evidence, never a
Sheetwrite win.
Paged full mode also checks the exact chunk/cell evidence left by a complete
cache-bounded traversal; renderer success cells require internally consistent,
finite heap samples below broad safety ceilings.

Relative wall-clock comparisons are a separate controlled operation:

```sh
# Strict by default. Baseline, fresh typed renderer artifact, current harness
# hashes, OS/architecture/CPU/runtime/browser, power mode, and concurrency must
# all match. Every mismatch or regression exits nonzero.
bun run bench:check -- \
  --baseline results/render-baseline.json \
  --fresh results/render-fresh.json \
  --power-mode balanced \
  --concurrency 1

# Explicit local diagnosis only. This prints a conspicuous NON-GATING banner
# and exact fingerprint-field mismatches; CI rejects this flag.
bun run bench:check -- \
  --baseline results/render-baseline.json \
  --fresh results/render-fresh.json \
  --power-mode balanced \
  --concurrency 1 \
  --report-only
```

The numeric comparator consumes every valid post-warmup raw sample, reports
median, p95, and MAD, and never selects a fastest round. A cell regresses only
when its reviewed ratio limit **and** its recorded absolute noise floor are both
exceeded.

The approved baseline is machine-pinned and local; CI intentionally runs only
deterministic smoke matrices and broad safety ceilings, not wall-clock timing
comparisons. `bench:check` fails closed whenever the current harness, runner, or
declared controls differ from that baseline.

Generate reviewed baseline evidence separately from product optimizations:

```sh
# Refuses a dirty tree; runs at least ten full controlled rounds; writes a
# candidate and retains the typed raw-round artifact. It does not touch the
# approved baseline.
bun run bench:baseline:candidate -- \
  --power-mode balanced \
  --concurrency 1

# Promotion is intentionally explicit and must be reviewed as a standalone
# baseline-only diff:
bun run bench:baseline:candidate -- \
  --power-mode balanced \
  --concurrency 1 \
  --write-baseline
```

For deterministic review/testing, `--input path/to/raw-render.json` derives a
candidate from an existing artifact containing at least ten complete rounds.
`--diagnostic` permits a dirty-tree candidate but can never write the approved
baseline. Raw samples, observed MAD, absolute floors, source hashes, commit, and
the full runner fingerprint remain in the candidate for review.

─────────────────────────────────────────────────────────────────────────────

## Results — data layer (fresh generated capture)

Captured by `bun run bench:data` on 2026-07-13 at 22:47 UTC+07, core commit
`844da4e`, Bun 1.3.14, linux/x64, 12th Gen Intel Core i9-12900H (14 cores /
20 logical CPUs). The run uses the seeded dataset and warmed median/p95 protocol
above. Absolute times and ratios are runner-specific.

The command generates both authoritative views from the same in-memory result:

- [`results/data-results.md`](./results/data-results.md) — all tables, including
  both-engine 1K/10K comparisons, 1K→1M scaling, derived ratios, and caveats;
- [`results/data-results.json`](./results/data-results.json) — raw statistics,
  iteration counts, memory bytes, environment, and workload metadata.

Do not copy the generated tables back into this file: one generated report avoids
stale ratios after a rerun. In this capture, Sheetwrite's 1M-row medians were
283 ms ingest, 0.011 ms for a 50×5 window, 23.45 ms sort, 3.38 ms filter, and
1.80 ms aggregate. Exact isolated WASM growth was 207.13 MiB (217 bytes/row)
for the five-column dataset. See the generated report for p95 values,
Handsontable comparisons, asymmetry notes, and smaller sizes.

### Memory — 1M-row paged datasource store (exact, isolated processes)

`bun run --filter '@sheetwrite/bench' bench:paged` spawns a clean process for
each scenario and records both WASM linear-memory growth and live chunk bytes in
`results/paged-results.json`. The five numeric columns isolate cell storage from
string-pool growth.

| scenario | WASM delta | live chunk bytes | chunks | loaded cells | dirty cells |
|---|---:|---:|---:|---:|---:|
| empty datasource | 0.06 MiB | 0.00 MiB | 0 | 0 | 0 |
| +15 virtual padding columns | 0.06 MiB | 0.00 MiB | 0 | 0 | 0 |
| 30-row viewport | 0.31 MiB | 0.26 MiB | 5 | 150 | 0 |
| sequential scroll through 1% | 0.81 MiB | 0.78 MiB | 15 | 50,000 | 0 |
| sequential scroll through 10% | 6.56 MiB | 6.47 MiB | 125 | 500,000 | 0 |
| sequential scroll through 100% | 32.19 MiB | 31.99 MiB | 618 | 2,513,728 | 0 |
| 100 edits in unloaded chunks | 5.25 MiB | 5.18 MiB | 100 | 100 | 100 |

The empty store and virtual padding allocate no chunks. A complete sequential
scan stays at the configured 32 MiB clean-chunk budget; dirty chunks remain
resident until acknowledgement and may exceed that budget by design. Repeated
12-run samples captured on the same runner measured 1M-row construction at
0.072 ms median (1.44 ms p95), first-page load at 0.813 ms (4.53 ms p95), and a
distant-page load at 0.756 ms (2.17 ms p95).

### Notes & caveats

- Handsontable edits are wrapped in `suspendRender`/`resumeRender` to isolate the
  data path; in interactive use it also repaints per edit.
- Handsontable has no native column aggregate; its sum is plain JS over
  `getSourceDataAtCol`.
- Handsontable headless ceiling: one 100k construct ≈ 26 s (renders ~131k
  `<tr>`s); it cannot virtualize without browser layout, hence 100k–1M live in
  the browser bench.
- Sheetwrite memory is the exact WASM `memory.buffer` byteLength delta. Bun's
  `process.heapUsed` conflates the WASM `ArrayBuffer` with the JS heap, so it is
  not used. Handsontable's headless heap is dominated by the non-virtualized
  all-rows DOM (≈141 MiB at 1k, ≈1.2 GiB at 10k under happy-dom) and is not a
  comparable figure — see the browser bench.

─────────────────────────────────────────────────────────────────────────────

## Results — render (generated, auditable capture)

The authoritative renderer evidence is
[`results/render-results.json`](./results/render-results.json). It contains the
protocol and environment metadata, counterbalanced process order, every raw
sample and operation count, validation observations, memory deltas, launch
attempts, structured failures, and the complete expected/observed matrix.

[`results/render-results.md`](./results/render-results.md) is generated from that
JSON and visibly marks failed or incomplete cells. Never edit it by hand. Run
`bun run bench:render:validate` to prove the JSON schema, matrix completeness,
run IDs, finite samples, summaries, and byte-stable derived Markdown.

Absolute timings are machine-specific characterization data, not statistical
significance claims. Inspect raw samples and validation/failure envelopes before
quoting a result; do not treat an unavailable comparator as a Sheetwrite win.

─────────────────────────────────────────────────────────────────────────────

## Interpretation boundaries

- The generated data report computes every comparison from one capture. Rerun
  it before quoting a ratio; do not mix numbers from different machines or
  commits.
- The headless ingest paths are intentionally asymmetric: Sheetwrite constructs
  its store without rendering, while Handsontable construction includes its
  happy-dom view. Browser render results are the at-scale UI comparison.
- The browser table is a single local capture, not a product-wide or
  cross-device guarantee. Median, p95, dropped frames, viewport, sample count,
  runtime, host, and failure state are part of the result.
- Sheetwrite's observed window-read scaling follows its bulk visible-window
  API. That architectural fact does not imply every operation is constant-time:
  ingest, sort, filter, formulas, structural edits, and memory still scale with
  affected data.
- Google Sheets is not benchmarked here. Hosted service, network, account,
  browser, and product behavior prevent a controlled library comparison, so no
  relative performance claim is made.

─────────────────────────────────────────────────────────────────────────────

## String-pool lifetime controls

`src/string-pool-bench.ts` measures a 1M-row repeated-text ingest, 100k
committed edits, packed window reads, and distinct-value scans. Set
`STRING_POOL_BENCH_MODE=lifetime` for the 1M-distinct-string all-live rebuild
and retained text ownership after clearing and unique edits. That mode records
the cold sweep and seven additional sweeps; its maximum includes the cold
sample. `src/string-pool-read-bench.ts` independently measures 1M distinct-row
ingest and the public cached `getVisibleWindow` path.

Both harnesses run `Bun.gc(true)` before each timed read, outside the timed
span. Without it the read row timed the JS heap the write fixture left behind:
on Linux, develop's `setSparseBlock` read 1.22× slower than 0.6.1's with
identical engine state, and 0.989× after one collection (#651).

Run each sample in a fresh process. To select a built baseline without changing
its checkout, set `STRING_POOL_WASM_ROOT` to its `packages/wasm` directory for
the first harness, and `STRING_POOL_CHECKOUT` to its checkout for the public
read harness. For example, from the repository root:

```sh
bun bench/src/string-pool-bench.ts
STRING_POOL_BENCH_MODE=lifetime bun bench/src/string-pool-bench.ts
bun bench/src/string-pool-read-bench.ts
```

The architecture review capture in
[`results/string-pool-lifetime-results.json`](./results/string-pool-lifetime-results.json)
used exclusive, memory-capped execution pinned to one CPU, three A/A control
rounds, and five alternating ABBA/BAAB rounds. Each process discarded one
warmup before seven samples. Reported comparisons use medians of per-round
medians; the evidence records the raw round reductions and A/A noise bands.
The maximum observed 1M-distinct all-live sweep was **68.62 ms**, not a
cross-device latency guarantee. Post-loop text/index allocation fell from
84,312,948 bytes to 353,024 bytes; this excludes dense cell buffers and does
not claim that committed WebAssembly memory shrinks.

## Files

```
bench/
  package.json            # data, paged, range, formula, render, and check scripts
  src/
    dataset.ts            # seeded deterministic comparison data
    formula-dataset.ts    # deterministic formula topologies
    stats.ts              # warm-up, aggregate timing, median/p95/MAD, ordering
    dom-setup.ts           # happy-dom bootstrap for headless Handsontable
    range-bench.ts         # large-range mutation and query timing
    data-bench.ts          # headless data-layer comparison
    paged-bench.ts         # isolated allocation-lazy storage probes
    formula-bench.ts       # correctness-gated formula timing/memory suite
    handsontable-runtime.ts # validated public runtime boundary
    render-bench.ts        # browser adapters and page orchestration
    render-scenarios.ts    # shared scenarios, checkpoints, aggregate timing
    render-protocol.ts     # result schema, completeness, Markdown generator
    render-driver.ts       # fresh-process Playwright runner and persistence
    render-bench.html      # render benchmark page shell
    forced-layout-bench.ts # forced style and layout per input step (Chromium trace)
    forced-layout-page.ts  # its page: one grid, one action per page load
    check.ts               # regression checks against captured results
    controlled-baseline.ts # reviewed baseline schema and raw-round reduction
    gate-protocol.ts       # exact matrices, resource/stat checks, fingerprints
    generate-baseline.ts   # non-overwriting controlled candidate generation
    render-gate.ts         # exact full/smoke renderer gate policies
    reader-bench.ts        # one-engine CellStore reader timing (40 readers)
    reader-gate.ts         # paired ABBA reader gate and noise-floor writer
    verify.ts              # deterministic CI smoke orchestration and artifacts
    version-comparison.ts  # published releases against each other (upgrade guide table)
  results/
    data-results.{md,json} # generated by bench:data
    formula-results.{md,json} # generated by bench:formula[:smoke]
    paged-results.json     # generated by bench:paged
    render-results.{md,json} # generated by bench:render
    reader-noise-floor.json # per-reader limits, written by reader-gate --write-floor
    reader-baseline-0.5.x.json # 0.5.x-vs-tip reader summary (documentation only)
    version-comparison/    # bench:version-comparison per machine, and the table
```
