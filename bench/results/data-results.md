## Headless data-layer results

Bun 1.4.5 · linux/x64 · seeded dataset (id/date/customer/city/amount) · median (p95) over warmed-up iterations · lower is better.
Measured engines: Sheetwrite 0.7.4; Handsontable 18.1.2.

### Head-to-head (both engines, headless)

Both grids run identical workloads at 1k/10k — the sizes Handsontable completes headlessly (it renders every row without a layout engine).

#### Ingest N rows

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.599 (1.02) | 476 (629) | **794.1× faster** |
| 10,000 | 3.87 (5.34) | 4645 (5009) | **1199.0× faster** |

#### Read 50×5 window

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.012 (0.022) | 0.217 (0.242) | **18.3× faster** |
| 10,000 | 0.013 (0.014) | 0.229 (0.257) | **17.4× faster** |

#### 1000 single-cell edits

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 16.65 (29.15) | 210 (321) | **12.6× faster** |
| 10,000 | 7.77 (16.42) | 421 (516) | **54.2× faster** |

#### Sort by amount (numeric)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.196 (0.379) | 162 (193) | **827.2× faster** |
| 10,000 | 0.348 (0.632) | 1566 (1728) | **4500.5× faster** |

#### Filter city contains "Tokyo"

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.154 (0.238) | 72.30 (102) | **469.5× faster** |
| 10,000 | 0.156 (0.178) | 671 (708) | **4308.0× faster** |

#### Compose city and customer contains filters

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.205 (0.305) | 140 (150) | **683.1× faster** |
| 10,000 | 0.424 (0.451) | 1353 (1490) | **3188.9× faster** |

#### Distinct low-cardinality city values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.086 (0.101) | 0.166 (0.203) | **1.9× faster** |
| 10,000 | 0.059 (0.064) | 1.28 (1.93) | **21.6× faster** |

#### Distinct high-cardinality customer values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.113 (0.971) | 0.199 (0.229) | **1.8× faster** |
| 10,000 | 0.427 (1.20) | 1.77 (2.01) | **4.1× faster** |

#### Sum amount (aggregate)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.003 (0.003) | 0.170 (0.178) | **60.4× faster** |
| 10,000 | 0.024 (0.025) | 1.44 (1.47) | **59.3× faster** |

### Sheetwrite data-engine scaling (1k → 1M) — median (p95) ms

Handsontable is omitted at 100k–1M (headless render-all infeasible); the at-scale comparison is the browser render benchmark.

| rows | Ingest N rows | Read 50×5 window | 1000 single-cell edits | Sort by amount (numeric) | Filter city contains "Tokyo" | Compose city and customer contains filters | Distinct low-cardinality city values | Distinct high-cardinality customer values | Sum amount (aggregate) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.599 (1.02) | 0.012 (0.022) | 16.65 (29.15) | 0.196 (0.379) | 0.154 (0.238) | 0.205 (0.305) | 0.086 (0.101) | 0.113 (0.971) | 0.003 (0.003) |
| 10,000 | 3.87 (5.34) | 0.013 (0.014) | 7.77 (16.42) | 0.348 (0.632) | 0.156 (0.178) | 0.424 (0.451) | 0.059 (0.064) | 0.427 (1.20) | 0.024 (0.025) |
| 100,000 | 38.84 (53.77) | 0.015 (0.016) | 6.56 (12.43) | 2.57 (2.88) | 0.404 (0.410) | 2.78 (2.91) | 0.171 (0.181) | 3.62 (3.72) | 0.254 (0.260) |
| 500,000 | 207 (238) | 0.018 (0.020) | 6.46 (6.68) | 12.57 (13.11) | 1.46 (1.47) | 13.72 (13.79) | 0.671 (0.691) | 18.33 (18.39) | 1.21 (1.23) |
| 1,000,000 | 413 (418) | 0.019 (0.020) | 7.40 (9.98) | 26.26 (26.35) | 2.96 (3.00) | 27.10 (27.20) | 1.30 (1.32) | 38.72 (38.73) | 2.41 (2.50) |

### Sheetwrite query scenarios — median (p95) ms

Measured on the Sheetwrite engine only: multi-key sorts, value-set filters and an all-numeric ingest exercise its Rust query engine and its columnar ingest, which no other engine here implements. A pick count larger than the sheet saturates at the row count. The 50,000-pick filter is measured at 100,000 rows only: it compares every row with every picked value today, so a larger sheet would need minutes for a single sample.

| rows | Sort by 3 keys (text, number, date) | Sort amount over "Tokyo" city candidates | Filter customer by 10 picked values | Filter customer by 1,000 picked values | Filter customer by 50,000 picked values | Open the AutoFilter dropdown of city (filtered) | Apply an AutoFilter value filter to city | AutoComplete's first typed key over the customer column | Ingest N rows (5 numeric columns) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.268 (0.605) | 0.152 (0.556) | 0.177 (0.608) | 0.501 (0.906) | — | — | — | — | 0.169 (0.227) |
| 10,000 | 1.08 (2.16) | 0.236 (0.246) | 0.199 (0.208) | 0.536 (0.599) | — | — | — | — | 0.645 (0.866) |
| 100,000 | 11.62 (12.08) | 1.33 (1.59) | 0.629 (0.661) | 1.05 (1.20) | 13.91 (13.93) | 0.316 (0.436) | 2.89 (3.18) | 7.81 (14.84) | 5.29 (5.43) |
| 500,000 | 64.72 (65.03) | 6.54 (6.60) | 2.49 (2.52) | 2.98 (3.34) | — | — | — | — | 24.39 (25.16) |
| 1,000,000 | 141 (147) | 13.81 (15.09) | 4.82 (5.19) | 5.31 (5.41) | — | — | — | — | 45.80 (45.88) |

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
