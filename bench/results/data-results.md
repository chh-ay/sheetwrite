## Headless data-layer results

Bun 1.4.4 · linux/x64 · seeded dataset (id/date/customer/city/amount) · median (p95) over warmed-up iterations · lower is better.
Measured engines: Sheetwrite 0.7.0; Handsontable 18.1.2.

### Head-to-head (both engines, headless)

Both grids run identical workloads at 1k/10k — the sizes Handsontable completes headlessly (it renders every row without a layout engine).

#### Ingest N rows

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.803 (2.39) | 791 (989) | **985.6× faster** |
| 10,000 | 5.72 (5.93) | 6402 (6818) | **1118.4× faster** |

#### Read 50×5 window

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.018 (0.039) | 0.379 (0.421) | **20.9× faster** |
| 10,000 | 0.017 (0.022) | 0.401 (0.441) | **23.0× faster** |

#### 1000 single-cell edits

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 24.41 (44.23) | 320 (476) | **13.1× faster** |
| 10,000 | 12.45 (23.33) | 620 (767) | **49.8× faster** |

#### Sort by amount (numeric)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.248 (0.267) | 253 (287) | **1019.7× faster** |
| 10,000 | 0.492 (1.07) | 2272 (2600) | **4622.8× faster** |

#### Filter city contains "Tokyo"

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.195 (0.304) | 112 (136) | **572.7× faster** |
| 10,000 | 0.194 (0.228) | 934 (988) | **4813.4× faster** |

#### Compose city and customer contains filters

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.274 (0.350) | 205 (234) | **750.1× faster** |
| 10,000 | 0.577 (1.32) | 2021 (2162) | **3504.4× faster** |

#### Distinct low-cardinality city values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.112 (0.227) | 0.273 (0.317) | **2.4× faster** |
| 10,000 | 0.079 (0.090) | 2.32 (3.19) | **29.2× faster** |

#### Distinct high-cardinality customer values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.169 (1.48) | 0.317 (0.362) | **1.9× faster** |
| 10,000 | 0.731 (1.62) | 3.02 (3.12) | **4.1× faster** |

#### Sum amount (aggregate)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.004 (0.004) | 0.289 (0.311) | **66.9× faster** |
| 10,000 | 0.037 (0.038) | 2.62 (2.68) | **70.1× faster** |

### Sheetwrite data-engine scaling (1k → 1M) — median (p95) ms

Handsontable is omitted at 100k–1M (headless render-all infeasible); the at-scale comparison is the browser render benchmark.

| rows | Ingest N rows | Read 50×5 window | 1000 single-cell edits | Sort by amount (numeric) | Filter city contains "Tokyo" | Compose city and customer contains filters | Distinct low-cardinality city values | Distinct high-cardinality customer values | Sum amount (aggregate) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.803 (2.39) | 0.018 (0.039) | 24.41 (44.23) | 0.248 (0.267) | 0.195 (0.304) | 0.274 (0.350) | 0.112 (0.227) | 0.169 (1.48) | 0.004 (0.004) |
| 10,000 | 5.72 (5.93) | 0.017 (0.022) | 12.45 (23.33) | 0.492 (1.07) | 0.194 (0.228) | 0.577 (1.32) | 0.079 (0.090) | 0.731 (1.62) | 0.037 (0.038) |
| 100,000 | 56.88 (58.01) | 0.019 (0.020) | 10.31 (18.20) | 3.86 (4.15) | 0.598 (0.817) | 4.21 (4.38) | 0.248 (0.261) | 6.42 (6.81) | 0.389 (0.397) |
| 500,000 | 310 (314) | 0.021 (0.022) | 10.32 (13.59) | 18.91 (19.64) | 2.32 (2.33) | 20.86 (20.93) | 1.00 (1.04) | 32.36 (32.42) | 1.87 (1.88) |
| 1,000,000 | 628 (636) | 0.026 (0.027) | 11.05 (14.77) | 38.39 (38.76) | 4.74 (4.79) | 41.34 (42.25) | 1.95 (1.98) | 69.73 (71.71) | 3.71 (3.73) |

### Sheetwrite query scenarios — median (p95) ms

Measured on the Sheetwrite engine only: multi-key sorts, value-set filters and an all-numeric ingest exercise its Rust query engine and its columnar ingest, which no other engine here implements. A pick count larger than the sheet saturates at the row count. The 50,000-pick filter is measured at 100,000 rows only: it compares every row with every picked value today, so a larger sheet would need minutes for a single sample.

| rows | Sort by 3 keys (text, number, date) | Sort amount over "Tokyo" city candidates | Filter customer by 10 picked values | Filter customer by 1,000 picked values | Filter customer by 50,000 picked values | Open the AutoFilter dropdown of city (filtered) | Apply an AutoFilter value filter to city | AutoComplete's first typed key over the customer column | Ingest N rows (5 numeric columns) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.343 (0.524) | 0.187 (0.623) | 0.225 (1.51) | 0.722 (1.48) | — | — | — | — | 0.219 (0.290) |
| 10,000 | 1.54 (1.99) | 0.315 (0.425) | 0.256 (0.276) | 0.736 (1.32) | — | — | — | — | 0.862 (0.887) |
| 100,000 | 16.67 (18.26) | 1.80 (1.86) | 0.888 (0.943) | 1.47 (1.92) | 25.28 (28.33) | 0.454 (0.508) | 5.42 (6.05) | 13.05 (24.49) | 7.43 (8.40) |
| 500,000 | 92.94 (101) | 8.96 (9.12) | 3.60 (3.69) | 4.24 (4.36) | — | — | — | — | 34.78 (34.79) |
| 1,000,000 | 201 (210) | 18.82 (20.87) | 7.01 (7.06) | 7.75 (8.52) | — | — | — | — | 66.27 (66.78) |

Fixtures: sort-multi-key — grouped-customer-v2 (97 repeated customers, 8 amount buckets, dates reversed against row order); sort-with-candidates — seeded-dataset-v1; filter-value-set-10 — seeded-dataset-v1; filter-value-set-1000 — seeded-dataset-v1; filter-value-set-50000 — seeded-dataset-v1; autofilter-dropdown — seeded-dataset-v1; autofilter-apply-values — seeded-dataset-v1; autocomplete-first-key — seeded-dataset-v1; ingest-numeric-only — numeric-five-column-v1.

### Memory

Sheetwrite's exact data footprint — the WASM linear-memory growth for a single ingest, sampled in a clean isolated process. The whole columnar store (id/date/customer/city/amount) lives here; JS-side retained state is O(columns + unique styles + active view), never O(cells).

| rows | Sheetwrite data (WASM columnar store) | bytes/row |
|---:|---:|---:|
| 1,000 | 0.38 MiB | 393 B |
| 10,000 | 3.13 MiB | 328 B |
| 100,000 | 27.31 MiB | 286 B |
| 500,000 | 160.00 MiB | 336 B |
| 1,000,000 | 301.94 MiB | 317 B |

**Notes**
- Handsontable edit: edits wrapped in suspendRender/resumeRender to isolate the data path
- Handsontable aggregate: no native aggregate API — summed in plain JS over getSourceDataAtCol
- Handsontable headless ceiling: a single 100k construct measured ~26 s (renders ~131k `<tr>`s); it cannot virtualize without browser layout, so 100k–1M are measured in the browser bench instead.
- Sheetwrite memory is the WASM `memory.buffer` byteLength delta (exact). bun's `process.heapUsed` conflates the WASM ArrayBuffer with the JS heap, so it is not used here.
- Handsontable's representative memory is captured in the browser render benchmark; its headless heap is dominated by the non-virtualized all-rows DOM (≈141 MiB at 1k, ≈1.2 GiB at 10k under happy-dom) and is not comparable.
