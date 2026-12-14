## Headless data-layer results

Bun 1.4.5 · linux/x64 · seeded dataset (id/date/customer/city/amount) · median (p95) over warmed-up iterations · lower is better.
Measured engines: Sheetwrite 0.7.4; Handsontable 18.1.2.

### Head-to-head (both engines, headless)

Both grids run identical workloads at 1k/10k — the sizes Handsontable completes headlessly (it renders every row without a layout engine).

#### Ingest N rows

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.481 (1.69) | 407 (501) | **848.0× faster** |
| 10,000 | 3.01 (3.24) | 3753 (3878) | **1246.5× faster** |

#### Read 50×5 window

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.010 (0.017) | 0.186 (0.210) | **18.6× faster** |
| 10,000 | 0.010 (0.012) | 0.207 (0.220) | **20.9× faster** |

#### 1000 single-cell edits

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 14.69 (26.13) | 165 (248) | **11.2× faster** |
| 10,000 | 7.16 (13.11) | 359 (436) | **50.1× faster** |

#### Sort by amount (numeric)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.154 (0.302) | 136 (157) | **877.9× faster** |
| 10,000 | 0.277 (0.414) | 1363 (1494) | **4917.4× faster** |

#### Filter city contains "Tokyo"

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.130 (0.212) | 59.33 (70.94) | **456.8× faster** |
| 10,000 | 0.130 (0.151) | 560 (591) | **4306.5× faster** |

#### Compose city and customer contains filters

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.182 (0.249) | 116 (130) | **638.7× faster** |
| 10,000 | 0.335 (0.475) | 1159 (1231) | **3463.4× faster** |

#### Distinct low-cardinality city values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.068 (0.088) | 0.136 (0.161) | **2.0× faster** |
| 10,000 | 0.049 (0.091) | 1.16 (1.74) | **23.7× faster** |

#### Distinct high-cardinality customer values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.091 (0.943) | 0.167 (0.193) | **1.8× faster** |
| 10,000 | 0.330 (1.82) | 1.58 (1.67) | **4.8× faster** |

#### Sum amount (aggregate)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.002 (0.002) | 0.135 (0.143) | **63.6× faster** |
| 10,000 | 0.018 (0.019) | 1.29 (1.32) | **70.0× faster** |

### Sheetwrite data-engine scaling (1k → 1M) — median (p95) ms

Handsontable is omitted at 100k–1M (headless render-all infeasible); the at-scale comparison is the browser render benchmark.

| rows | Ingest N rows | Read 50×5 window | 1000 single-cell edits | Sort by amount (numeric) | Filter city contains "Tokyo" | Compose city and customer contains filters | Distinct low-cardinality city values | Distinct high-cardinality customer values | Sum amount (aggregate) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.481 (1.69) | 0.010 (0.017) | 14.69 (26.13) | 0.154 (0.302) | 0.130 (0.212) | 0.182 (0.249) | 0.068 (0.088) | 0.091 (0.943) | 0.002 (0.002) |
| 10,000 | 3.01 (3.24) | 0.010 (0.012) | 7.16 (13.11) | 0.277 (0.414) | 0.130 (0.151) | 0.335 (0.475) | 0.049 (0.091) | 0.330 (1.82) | 0.018 (0.019) |
| 100,000 | 31.66 (43.68) | 0.012 (0.013) | 5.91 (9.78) | 2.06 (2.43) | 0.329 (0.499) | 2.20 (2.35) | 0.142 (0.160) | 2.96 (3.05) | 0.194 (0.214) |
| 500,000 | 172 (179) | 0.015 (0.016) | 5.73 (5.83) | 10.34 (10.84) | 1.19 (1.20) | 10.99 (11.00) | 0.534 (0.547) | 15.04 (15.16) | 0.921 (0.976) |
| 1,000,000 | 346 (349) | 0.017 (0.018) | 6.35 (9.36) | 22.31 (22.94) | 2.34 (2.43) | 21.77 (22.01) | 1.05 (1.06) | 31.37 (31.42) | 1.88 (1.92) |

### Sheetwrite query scenarios — median (p95) ms

Measured on the Sheetwrite engine only: multi-key sorts, value-set filters and an all-numeric ingest exercise its Rust query engine and its columnar ingest, which no other engine here implements. A pick count larger than the sheet saturates at the row count. The 50,000-pick filter is measured at 100,000 rows only: it compares every row with every picked value today, so a larger sheet would need minutes for a single sample.

| rows | Sort by 3 keys (text, number, date) | Sort amount over "Tokyo" city candidates | Filter customer by 10 picked values | Filter customer by 1,000 picked values | Filter customer by 50,000 picked values | Open the AutoFilter dropdown of city (filtered) | Apply an AutoFilter value filter to city | AutoComplete's first typed key over the customer column | Ingest N rows (5 numeric columns) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.216 (0.368) | 0.135 (0.423) | 0.149 (0.546) | 0.382 (0.583) | — | — | — | — | 0.147 (0.214) |
| 10,000 | 0.809 (1.15) | 0.192 (0.239) | 0.165 (0.202) | 0.427 (0.484) | — | — | — | — | 0.587 (0.836) |
| 100,000 | 8.83 (9.30) | 0.936 (0.980) | 0.492 (0.501) | 0.845 (0.945) | 11.36 (11.55) | 0.262 (0.306) | 2.27 (2.43) | 6.45 (10.71) | 5.05 (5.18) |
| 500,000 | 48.69 (48.93) | 4.70 (4.73) | 1.95 (2.40) | 2.35 (2.44) | — | — | — | — | 23.63 (23.74) |
| 1,000,000 | 106 (110) | 9.86 (10.91) | 3.75 (3.77) | 4.24 (4.28) | — | — | — | — | 45.53 (45.69) |

Fixtures: sort-multi-key — grouped-customer-v2 (97 repeated customers, 8 amount buckets, dates reversed against row order); sort-with-candidates — seeded-dataset-v1; filter-value-set-10 — seeded-dataset-v1; filter-value-set-1000 — seeded-dataset-v1; filter-value-set-50000 — seeded-dataset-v1; autofilter-dropdown — seeded-dataset-v1; autofilter-apply-values — seeded-dataset-v1; autocomplete-first-key — seeded-dataset-v1; ingest-numeric-only — numeric-five-column-v1.

### Memory

Sheetwrite's exact data footprint — the WASM linear-memory growth for a single ingest, sampled in a clean isolated process. The whole columnar store (id/date/customer/city/amount) lives here; JS-side retained state is O(columns + unique styles + active view), never O(cells).

| rows | Sheetwrite data (WASM columnar store) | bytes/row |
|---:|---:|---:|
| 1,000 | 0.31 MiB | 328 B |
| 10,000 | 3.06 MiB | 321 B |
| 100,000 | 27.25 MiB | 286 B |
| 500,000 | 159.94 MiB | 335 B |
| 1,000,000 | 301.88 MiB | 317 B |

**Notes**
- Handsontable edit: edits wrapped in suspendRender/resumeRender to isolate the data path
- Handsontable aggregate: no native aggregate API — summed in plain JS over getSourceDataAtCol
- Handsontable headless ceiling: a single 100k construct measured ~26 s (renders ~131k `<tr>`s); it cannot virtualize without browser layout, so 100k–1M are measured in the browser bench instead.
- Sheetwrite memory is the WASM `memory.buffer` byteLength delta (exact). bun's `process.heapUsed` conflates the WASM ArrayBuffer with the JS heap, so it is not used here.
- Handsontable's representative memory is captured in the browser render benchmark; its headless heap is dominated by the non-virtualized all-rows DOM (≈141 MiB at 1k, ≈1.2 GiB at 10k under happy-dom) and is not comparable.
