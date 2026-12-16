## Headless data-layer results

Bun 1.4.5 · linux/x64 · seeded dataset (id/date/customer/city/amount) · median (p95) over warmed-up iterations · lower is better.
Measured engines: Sheetwrite 0.7.4; Handsontable 18.1.2.

### Head-to-head (both engines, headless)

Both grids run identical workloads at 1k/10k — the sizes Handsontable completes headlessly (it renders every row without a layout engine).

#### Ingest N rows

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.590 (2.34) | 544 (635) | **922.6× faster** |
| 10,000 | 3.89 (5.46) | 4442 (4655) | **1142.1× faster** |

#### Read 50×5 window

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.014 (0.022) | 0.234 (0.255) | **17.3× faster** |
| 10,000 | 0.013 (0.015) | 0.253 (0.268) | **18.8× faster** |

#### 1000 single-cell edits

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 14.14 (28.31) | 208 (313) | **14.7× faster** |
| 10,000 | 8.22 (14.41) | 421 (511) | **51.2× faster** |

#### Sort by amount (numeric)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.190 (0.380) | 163 (178) | **858.9× faster** |
| 10,000 | 0.351 (0.488) | 1570 (1717) | **4468.3× faster** |

#### Filter city contains "Tokyo"

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.154 (0.237) | 69.85 (95.95) | **454.8× faster** |
| 10,000 | 0.153 (0.176) | 650 (689) | **4256.5× faster** |

#### Compose city and customer contains filters

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.202 (0.467) | 143 (151) | **709.6× faster** |
| 10,000 | 0.416 (0.604) | 1366 (1486) | **3284.8× faster** |

#### Distinct low-cardinality city values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.079 (0.099) | 0.160 (0.183) | **2.0× faster** |
| 10,000 | 0.057 (0.064) | 1.24 (1.38) | **21.9× faster** |

#### Distinct high-cardinality customer values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.106 (0.534) | 0.198 (0.242) | **1.9× faster** |
| 10,000 | 0.426 (0.995) | 1.71 (1.80) | **4.0× faster** |

#### Sum amount (aggregate)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.003 (0.003) | 0.165 (0.175) | **58.8× faster** |
| 10,000 | 0.024 (0.025) | 1.40 (1.49) | **57.9× faster** |

### Sheetwrite data-engine scaling (1k → 1M) — median (p95) ms

Handsontable is omitted at 100k–1M (headless render-all infeasible); the at-scale comparison is the browser render benchmark.

| rows | Ingest N rows | Read 50×5 window | 1000 single-cell edits | Sort by amount (numeric) | Filter city contains "Tokyo" | Compose city and customer contains filters | Distinct low-cardinality city values | Distinct high-cardinality customer values | Sum amount (aggregate) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.590 (2.34) | 0.014 (0.022) | 14.14 (28.31) | 0.190 (0.380) | 0.154 (0.237) | 0.202 (0.467) | 0.079 (0.099) | 0.106 (0.534) | 0.003 (0.003) |
| 10,000 | 3.89 (5.46) | 0.013 (0.015) | 8.22 (14.41) | 0.351 (0.488) | 0.153 (0.176) | 0.416 (0.604) | 0.057 (0.064) | 0.426 (0.995) | 0.024 (0.025) |
| 100,000 | 39.98 (55.82) | 0.014 (0.015) | 7.02 (12.76) | 2.57 (2.84) | 0.404 (0.556) | 2.79 (2.98) | 0.170 (0.178) | 3.63 (3.73) | 0.254 (0.261) |
| 500,000 | 203 (215) | 0.016 (0.017) | 6.93 (7.08) | 12.64 (13.08) | 1.46 (1.57) | 13.68 (13.81) | 0.668 (0.692) | 18.49 (18.57) | 1.21 (1.23) |
| 1,000,000 | 409 (417) | 0.021 (0.022) | 8.33 (13.44) | 26.31 (26.36) | 2.97 (3.03) | 27.27 (27.48) | 1.30 (1.32) | 38.25 (38.34) | 2.40 (2.49) |

### Sheetwrite query scenarios — median (p95) ms

Measured on the Sheetwrite engine only: multi-key sorts, value-set filters and an all-numeric ingest exercise its Rust query engine and its columnar ingest, which no other engine here implements. A pick count larger than the sheet saturates at the row count. The 50,000-pick filter is measured at 100,000 rows only: it compares every row with every picked value today, so a larger sheet would need minutes for a single sample.

| rows | Sort by 3 keys (text, number, date) | Sort amount over "Tokyo" city candidates | Filter customer by 10 picked values | Filter customer by 1,000 picked values | Filter customer by 50,000 picked values | Open the AutoFilter dropdown of city (filtered) | Apply an AutoFilter value filter to city | AutoComplete's first typed key over the customer column | Ingest N rows (5 numeric columns) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.262 (1.13) | 0.149 (0.368) | 0.175 (0.617) | 0.504 (2.23) | — | — | — | — | 0.161 (0.233) |
| 10,000 | 1.07 (1.56) | 0.239 (0.344) | 0.198 (0.205) | 0.546 (0.582) | — | — | — | — | 0.642 (0.864) |
| 100,000 | 11.60 (12.02) | 1.32 (1.62) | 0.622 (0.631) | 1.05 (1.20) | 14.37 (14.41) | 0.317 (0.356) | 2.85 (3.19) | 7.81 (15.67) | 5.28 (5.52) |
| 500,000 | 64.81 (65.06) | 6.58 (6.67) | 2.50 (2.55) | 2.97 (3.19) | — | — | — | — | 24.52 (25.08) |
| 1,000,000 | 142 (147) | 13.81 (15.10) | 4.80 (4.93) | 5.28 (5.29) | — | — | — | — | 45.61 (45.64) |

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
