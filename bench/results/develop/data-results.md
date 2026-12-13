## Headless data-layer results

Bun 1.4.5 · linux/x64 · seeded dataset (id/date/customer/city/amount) · median (p95) over warmed-up iterations · lower is better.
Measured engines: Sheetwrite 0.7.4; Handsontable 18.1.2.

### Head-to-head (both engines, headless)

Both grids run identical workloads at 1k/10k — the sizes Handsontable completes headlessly (it renders every row without a layout engine).

#### Ingest N rows

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.471 (1.07) | 442 (507) | **938.5× faster** |
| 10,000 | 3.03 (3.14) | 4190 (4402) | **1382.1× faster** |

#### Read 50×5 window

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.010 (0.016) | 0.182 (0.201) | **18.6× faster** |
| 10,000 | 0.010 (0.012) | 0.229 (0.253) | **22.0× faster** |

#### 1000 single-cell edits

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 13.24 (24.47) | 163 (251) | **12.3× faster** |
| 10,000 | 7.75 (17.75) | 402 (484) | **51.9× faster** |

#### Sort by amount (numeric)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.152 (0.362) | 137 (147) | **900.4× faster** |
| 10,000 | 0.268 (0.336) | 1670 (1754) | **6221.5× faster** |

#### Filter city contains "Tokyo"

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.126 (0.185) | 57.73 (71.58) | **459.5× faster** |
| 10,000 | 0.128 (0.139) | 646 (686) | **5033.5× faster** |

#### Compose city and customer contains filters

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.166 (0.265) | 119 (148) | **717.6× faster** |
| 10,000 | 0.321 (0.512) | 1403 (1491) | **4375.3× faster** |

#### Distinct low-cardinality city values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.067 (0.080) | 0.140 (0.179) | **2.1× faster** |
| 10,000 | 0.048 (0.052) | 1.20 (1.34) | **25.0× faster** |

#### Distinct high-cardinality customer values

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.091 (0.913) | 0.168 (0.203) | **1.9× faster** |
| 10,000 | 0.322 (0.966) | 1.61 (1.73) | **5.0× faster** |

#### Sum amount (aggregate)

| rows | Sheetwrite median (p95) ms | Handsontable median (p95) ms | Sheetwrite |
|---:|---:|---:|:--|
| 1,000 | 0.002 (0.002) | 0.137 (0.156) | **66.6× faster** |
| 10,000 | 0.018 (0.019) | 1.34 (1.42) | **73.7× faster** |

### Sheetwrite data-engine scaling (1k → 1M) — median (p95) ms

Handsontable is omitted at 100k–1M (headless render-all infeasible); the at-scale comparison is the browser render benchmark.

| rows | Ingest N rows | Read 50×5 window | 1000 single-cell edits | Sort by amount (numeric) | Filter city contains "Tokyo" | Compose city and customer contains filters | Distinct low-cardinality city values | Distinct high-cardinality customer values | Sum amount (aggregate) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.471 (1.07) | 0.010 (0.016) | 13.24 (24.47) | 0.152 (0.362) | 0.126 (0.185) | 0.166 (0.265) | 0.067 (0.080) | 0.091 (0.913) | 0.002 (0.002) |
| 10,000 | 3.03 (3.14) | 0.010 (0.012) | 7.75 (17.75) | 0.268 (0.336) | 0.128 (0.139) | 0.321 (0.512) | 0.048 (0.052) | 0.322 (0.966) | 0.018 (0.019) |
| 100,000 | 31.08 (43.56) | 0.012 (0.013) | 6.19 (9.43) | 1.99 (2.20) | 0.317 (0.363) | 2.12 (2.24) | 0.135 (0.188) | 2.88 (2.95) | 0.189 (0.215) |
| 500,000 | 167 (176) | 0.015 (0.017) | 5.80 (5.91) | 10.25 (10.63) | 1.12 (1.25) | 10.82 (10.92) | 0.531 (0.541) | 15.56 (15.62) | 0.916 (0.970) |
| 1,000,000 | 338 (341) | 0.016 (0.017) | 5.86 (9.47) | 22.60 (22.73) | 2.34 (2.36) | 21.62 (21.78) | 1.04 (1.05) | 31.72 (31.97) | 1.88 (1.92) |

### Sheetwrite query scenarios — median (p95) ms

Measured on the Sheetwrite engine only: multi-key sorts, value-set filters and an all-numeric ingest exercise its Rust query engine and its columnar ingest, which no other engine here implements. A pick count larger than the sheet saturates at the row count. The 50,000-pick filter is measured at 100,000 rows only: it compares every row with every picked value today, so a larger sheet would need minutes for a single sample.

| rows | Sort by 3 keys (text, number, date) | Sort amount over "Tokyo" city candidates | Filter customer by 10 picked values | Filter customer by 1,000 picked values | Filter customer by 50,000 picked values | Open the AutoFilter dropdown of city (filtered) | Apply an AutoFilter value filter to city | AutoComplete's first typed key over the customer column | Ingest N rows (5 numeric columns) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.205 (0.464) | 0.123 (0.405) | 0.146 (0.514) | 0.381 (1.19) | — | — | — | — | 0.148 (0.195) |
| 10,000 | 0.815 (1.04) | 0.190 (0.210) | 0.162 (0.206) | 0.420 (0.471) | — | — | — | — | 0.586 (0.780) |
| 100,000 | 9.15 (9.49) | 0.986 (1.34) | 0.481 (0.523) | 0.813 (0.935) | 11.15 (11.25) | 0.253 (0.286) | 2.20 (2.35) | 6.31 (11.31) | 5.12 (5.23) |
| 500,000 | 50.47 (50.67) | 5.00 (5.04) | 1.92 (2.00) | 2.35 (2.40) | — | — | — | — | 24.26 (24.64) |
| 1,000,000 | 110 (114) | 10.79 (11.72) | 3.73 (3.77) | 4.13 (4.18) | — | — | — | — | 46.31 (46.45) |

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
