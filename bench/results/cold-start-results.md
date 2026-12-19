# Cold-start benchmark

Sheetwrite 0.8.0 and Handsontable 18.1.2, production builds served with Brotli from 127.0.0.1. Headless Chromium 160.0.8195.19 on linux-i9-12900h, 1280 × 800 window. 2,000 rows × 8 columns, completed rows locked, two dropdown columns. 15 rounds, each variant in a fresh browser profile per round. Median (min–max, MAD); times since navigation start.

Load average (1, 5, 15 min) 2.2, 2.1, 2.0 at the start and 1.7, 2.5, 2.3 at the end; performance profile balanced, energy preference balance_performance, CPU frequency capped at 3.4 GHz, one core left out.

| Metric | handsontable | sheetwrite | sheetwrite-after-mount |
|---|---:|---:|---:|
| First frame with values, cold | 134.4 ms (132.2–190.3, MAD 2.2) | 120.6 ms (111.7–157.4, MAD 6.1) | 164.0 ms (156.8–207.8, MAD 2.6) |
| First frame with values, warm | 58.3 ms (45.9–68.5, MAD 4.0) | 41.7 ms (39.7–60.1, MAD 1.9) | 78.8 ms (75.1–112.2, MAD 1.4) |
| Loading cover gone, cold | — | 132.5 ms (122.5–173.8, MAD 7.6) | 174.2 ms (167.2–222.4, MAD 2.8) |
| Layout shift until settled, cold | 0.000 | 0.000 | 0.000 |
| Blocking time until values show, cold | 37.0 ms (36.0–81.0, MAD 1.0) | 0.0 ms | 23.0 ms (20.0–61.0, MAD 1.0) |
| Blocking time until values show, warm | 0.0 ms | 0.0 ms | 0.0 ms (0.0–18.0, MAD 0.0) |
| Blocking time until settled, cold | 37.0 ms (36.0–81.0, MAD 1.0) | 0.0 ms | 23.0 ms (20.0–61.0, MAD 1.0) |
| Longest task over 50 ms, cold | 87.0 ms (86.0–131.0, MAD 1.0) | 0.0 ms | 73.0 ms (70.0–111.0, MAD 1.0) |
| Transferred before values show, cold | 301 KiB | 723 KiB | 723 KiB |
| Transferred by settle, cold | 301 KiB | 757 KiB | 757 KiB |
|   JS transferred | 280 KiB | 297 KiB | 297 KiB |
|   JS decoded | 1,484 KiB | 1,141 KiB | 1,141 KiB |
|   WASM transferred | 0 KiB | 421 KiB | 421 KiB |
|   WASM decoded | 0 KiB | 1,329 KiB | 1,329 KiB |
|   CSS transferred | 20 KiB | 38 KiB | 38 KiB |
|   CSS decoded | 343 KiB | 622 KiB | 622 KiB |
| Transferred, warm | 1 KiB | 1 KiB | 1 KiB |
| Extra JS heap (V8) | 5.1 MiB (5.1–5.1, MAD 0.0) | 4.6 MiB (4.6–4.6, MAD 0.0) | 5.7 MiB (5.7–5.7, MAD 0.0) |
| Extra DOM heap (Blink) | 3.0 MiB (3.0–3.0, MAD 0.0) | 1.8 MiB (1.8–1.9, MAD 0.0) | 1.9 MiB (1.8–1.9, MAD 0.0) |
| WASM memory | 0.0 MiB | 2.1 MiB | 2.1 MiB |
| Other ArrayBuffers | 3.2 MiB | 0.4 MiB | 0.4 MiB |
| DOM elements | 611 | 428 | 428 |
| Write 3,000 cells in one call, applied | 37.2 ms (34.9–42.3, MAD 1.2) | 33.3 ms (32.5–55.7, MAD 0.8) | 30.1 ms (29.4–34.0, MAD 0.5) |
| Write 3,000 cells in one call, painted | 39.4 ms (36.9–44.5, MAD 1.2) | 43.2 ms (36.2–68.4, MAD 4.5) | 42.5 ms (33.0–45.8, MAD 2.0) |
| Write 3,000 cells one call each, painted | 14,322.6 ms (14,104.2–17,473.4, MAD 135.5) | 58.6 ms (56.8–74.9, MAD 1.8) | 58.0 ms (55.5–71.5, MAD 1.2) |
| Scroll: worst frame interval | 16.8 ms (16.8–50.0, MAD 0.0) | 16.8 ms | 16.8 ms |
| Scroll: stutters (frames ≥ 2 intervals) | 0 (0–3, MAD 0) | 0 | 0 |
| Scroll: average rate | 60.0 fps (58.8–60.0, MAD 0.0) | 60.0 fps (60.0–60.0, MAD 0.0) | 60.0 fps (60.0–60.0, MAD 0.0) |
| Scroll: median frame work | 1.0 ms (0.9–2.7, MAD 0.1) | 2.8 ms (2.3–4.7, MAD 0.3) | 2.5 ms (2.3–3.1, MAD 0.2) |
| Scroll: worst frame work | 22.1 ms (17.4–42.5, MAD 2.5) | 7.5 ms (3.8–25.1, MAD 3.4) | 4.4 ms (3.7–23.1, MAD 0.5) |

## Cold load timeline

### handsontable

| Step | Starts (ms) | Ends (ms) | Takes (ms) |
|---|---:|---:|---:|
| HTML arrived | 1.0 ms (0.8–1.3, MAD 0.1) |  |  |
| first script arrived | 10.3 ms (8.8–17.2, MAD 1.3) |  |  |
| last script before values arrived | 15.1 ms (13.0–19.2, MAD 1.5) |  |  |
| script start | 53.5 ms (51.0–64.9, MAD 1.9) |  |  |
| rows | 53.7 ms (51.1–65.2, MAD 1.8) | 55.6 ms (52.9–67.9, MAD 1.9) | 1.9 ms (1.8–2.7, MAD 0.1) |
| create grid | 55.7 ms (53.2–68.2, MAD 1.7) | 133.3 ms (131.0–188.4, MAD 2.3) | 78.6 ms (76.3–120.2, MAD 1.3) |
| first frame with values | 134.4 ms (132.2–190.3, MAD 2.2) |  |  |

### sheetwrite

| Step | Starts (ms) | Ends (ms) | Takes (ms) |
|---|---:|---:|---:|
| HTML arrived | 1.1 ms (0.8–1.3, MAD 0.1) |  |  |
| first script arrived | 10.7 ms (9.1–12.9, MAD 1.3) |  |  |
| script start | 45.6 ms (42.3–55.2, MAD 2.0) |  |  |
| skeleton | 45.9 ms (42.4–55.7, MAD 2.0) | 46.7 ms (43.4–57.1, MAD 2.1) | 0.9 ms (0.8–1.4, MAD 0.1) |
| engine load | 46.7 ms (43.4–57.1, MAD 2.1) | 84.3 ms (77.6–97.6, MAD 4.3) | 37.4 ms (33.5–43.0, MAD 2.7) |
| rows | 67.3 ms (64.2–78.5, MAD 2.3) | 70.8 ms (66.9–81.8, MAD 2.8) | 2.9 ms (2.7–3.5, MAD 0.1) |
| last script before values arrived | 68.3 ms (65.0–79.8, MAD 3.0) |  |  |
| row conversion | 70.8 ms (66.9–81.8, MAD 2.8) | 71.6 ms (67.6–82.5, MAD 3.0) | 0.7 ms (0.5–0.8, MAD 0.1) |
| protected ranges | 71.6 ms (67.7–82.5, MAD 2.9) | 72.0 ms (67.9–82.8, MAD 3.1) | 0.2 ms (0.1–0.4, MAD 0.0) |
| engine WASM arrived | 76.4 ms (72.3–90.6, MAD 3.3) |  |  |
| create grid | 84.3 ms (77.6–97.6, MAD 4.3) | 113.7 ms (105.9–147.4, MAD 5.3) | 29.9 ms (28.0–49.8, MAD 1.7) |
| first frame with values | 120.6 ms (111.7–157.4, MAD 6.1) |  |  |
| loading cover gone | 132.5 ms (122.5–173.8, MAD 7.6) |  |  |

### sheetwrite-after-mount

| Step | Starts (ms) | Ends (ms) | Takes (ms) |
|---|---:|---:|---:|
| HTML arrived | 1.0 ms (0.8–1.2, MAD 0.1) |  |  |
| first script arrived | 10.0 ms (9.2–11.2, MAD 0.6) |  |  |
| script start | 44.3 ms (42.3–49.1, MAD 1.3) |  |  |
| skeleton | 44.6 ms (42.5–49.4, MAD 1.3) | 45.4 ms (43.4–50.4, MAD 1.3) | 0.8 ms (0.8–1.0, MAD 0.0) |
| engine load | 45.4 ms (43.4–50.4, MAD 1.3) | 80.9 ms (77.9–91.3, MAD 2.0) | 35.4 ms (34.0–42.2, MAD 0.7) |
| rows | 66.1 ms (63.4–71.3, MAD 1.1) | 69.1 ms (66.3–73.9, MAD 1.3) | 3.0 ms (2.6–3.6, MAD 0.2) |
| last script before values arrived | 66.7 ms (64.0–71.2, MAD 1.6) |  |  |
| row conversion | 69.1 ms (66.3–73.9, MAD 1.3) | 69.7 ms (67.0–74.6, MAD 1.3) | 0.6 ms (0.5–1.0, MAD 0.0) |
| protected ranges | 69.8 ms (67.0–74.7, MAD 1.4) | 70.0 ms (67.2–74.8, MAD 1.3) | 0.2 ms (0.1–0.4, MAD 0.1) |
| engine WASM arrived | 74.4 ms (70.8–78.6, MAD 2.1) |  |  |
| create grid | 80.9 ms (77.9–91.3, MAD 2.0) | 110.5 ms (105.2–123.4, MAD 2.9) | 28.3 ms (27.3–39.2, MAD 0.7) |
| rules after mount | 110.5 ms (105.2–123.4, MAD 2.9) | 154.7 ms (148.0–195.0, MAD 2.5) | 44.4 ms (42.8–71.6, MAD 0.5) |
| first frame with values | 164.0 ms (156.8–207.8, MAD 2.6) |  |  |
| loading cover gone | 174.2 ms (167.2–222.4, MAD 2.8) |  |  |

## Files of one cold load (round 1)

### sheetwrite

| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |
|---|---|---:|---:|---:|
| /chunk-[hash].css | css | 38 | 622 | 9.7 |
| /chunk-[hash].js | js | 3 | 7 | 11.0 |
| /chunk-[hash].js | js | 251 | 1,009 | 14.7 |
| /chunk-[hash].js | js | 7 | 27 | 66.5 |
| /sheetwrite_wasm_bg.wasm | wasm | 421 | 1,329 | 73.8 |
| /chunk-[hash].js | js | 4 | 14 | 141.0 |
| /chunk-[hash].js | js | 2 | 6 | 142.4 |
| /chunk-[hash].js | js | 2 | 6 | 142.6 |
| /chunk-[hash].js | js | 2 | 5 | 142.6 |
| /chunk-[hash].js | js | 4 | 14 | 142.7 |
| /chunk-[hash].js | js | 2 | 5 | 143.7 |
| /chunk-[hash].js | js | 3 | 8 | 144.7 |
| /chunk-[hash].js | js | 2 | 6 | 145.3 |
| /chunk-[hash].js | js | 9 | 28 | 145.4 |
| 9 smaller files | — | 6 | 9 | — |

### sheetwrite-after-mount

| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |
|---|---|---:|---:|---:|
| /chunk-[hash].css | css | 38 | 622 | 8.4 |
| /chunk-[hash].js | js | 3 | 7 | 9.5 |
| /chunk-[hash].js | js | 251 | 1,009 | 12.7 |
| /chunk-[hash].js | js | 7 | 27 | 64.4 |
| /sheetwrite_wasm_bg.wasm | wasm | 421 | 1,329 | 72.3 |
| /chunk-[hash].js | js | 4 | 14 | 171.2 |
| /chunk-[hash].js | js | 2 | 6 | 171.9 |
| /chunk-[hash].js | js | 2 | 6 | 172.0 |
| /chunk-[hash].js | js | 2 | 5 | 172.8 |
| /chunk-[hash].js | js | 2 | 5 | 172.9 |
| /chunk-[hash].js | js | 4 | 14 | 172.9 |
| /chunk-[hash].js | js | 3 | 8 | 174.6 |
| /chunk-[hash].js | js | 9 | 28 | 175.0 |
| /chunk-[hash].js | js | 2 | 6 | 175.5 |
| 9 smaller files | — | 6 | 9 | — |

### handsontable

| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |
|---|---|---:|---:|---:|
| /chunk-[hash].css | css | 20 | 343 | 10.5 |
| /chunk-[hash].js | js | 3 | 7 | 12.0 |
| /chunk-[hash].js | js | 277 | 1,477 | 17.0 |
| 1 smaller files | — | 1 | 1 | — |
