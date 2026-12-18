# Cold-start benchmark

Sheetwrite 0.8.0 and Handsontable 18.1.2, production builds served with Brotli from 127.0.0.1. Headless Chromium 160.0.8195.19 on mac-m5-pro, 1280 × 800 window. 2,000 rows × 8 columns, completed rows locked, two dropdown columns. 15 rounds, each variant in a fresh browser profile per round. Median (min–max, MAD); times since navigation start.

Load average (1, 5, 15 min) 4.7, 9.2, 9.5 at the start and 5.1, 6.4, 7.9 at the end; power: AC Power.

| Metric | handsontable | sheetwrite | sheetwrite-after-mount |
|---|---:|---:|---:|
| First frame with values, cold | 63.6 ms (57.6–72.2, MAD 1.8) | 62.0 ms (56.8–69.9, MAD 3.1) | 83.8 ms (76.4–90.3, MAD 1.7) |
| First frame with values, warm | 24.9 ms (22.3–40.0, MAD 2.4) | 26.5 ms (20.9–36.6, MAD 1.4) | 38.6 ms (34.9–42.1, MAD 1.8) |
| Loading cover gone, cold | — | 217.1 ms (197.1–231.7, MAD 9.2) | 241.4 ms (226.8–251.3, MAD 5.1) |
| Blocking time until values show, cold | 0.0 ms | 0.0 ms | 0.0 ms |
| Blocking time until values show, warm | 0.0 ms | 0.0 ms | 0.0 ms |
| Blocking time until settled, cold | 0.0 ms | 0.0 ms | 0.0 ms |
| Longest task over 50 ms, cold | 0.0 ms | 0.0 ms | 0.0 ms |
| Transferred before values show, cold | 301 KiB | 722 KiB | 722 KiB |
| Transferred by settle, cold | 301 KiB | 756 KiB | 756 KiB |
|   JS transferred | 280 KiB | 296 KiB | 296 KiB |
|   JS decoded | 1,484 KiB | 1,138 KiB | 1,138 KiB |
|   WASM transferred | 0 KiB | 421 KiB | 421 KiB |
|   WASM decoded | 0 KiB | 1,329 KiB | 1,329 KiB |
|   CSS transferred | 20 KiB | 38 KiB | 38 KiB |
|   CSS decoded | 343 KiB | 622 KiB | 622 KiB |
| Transferred, warm | 1 KiB | 1 KiB | 1 KiB |
| Extra JS heap (V8) | 5.1 MiB (5.1–5.1, MAD 0.0) | 4.6 MiB (4.6–4.6, MAD 0.0) | 5.7 MiB (5.7–5.7, MAD 0.0) |
| Extra DOM heap (Blink) | 3.0 MiB (3.0–3.0, MAD 0.0) | 1.9 MiB (1.9–1.9, MAD 0.0) | 1.9 MiB (1.9–1.9, MAD 0.0) |
| WASM memory | 0.0 MiB | 2.1 MiB | 2.1 MiB |
| Other ArrayBuffers | 3.2 MiB | 0.3 MiB | 0.3 MiB |
| DOM elements | 611 | 428 | 428 |
| Write 3,000 cells in one call, applied | 18.8 ms (17.3–25.5, MAD 0.8) | 36.6 ms (34.9–49.7, MAD 1.0) | 84.2 ms (80.3–100.9, MAD 3.4) |
| Write 3,000 cells in one call, painted | 20.0 ms (18.5–33.0, MAD 0.7) | 40.9 ms (36.7–52.2, MAD 4.2) | 86.3 ms (82.9–102.8, MAD 3.4) |
| Write 3,000 cells one call each, painted | 6,317.2 ms (5,941.5–8,132.9, MAD 122.5) | 38.2 ms (36.7–41.8, MAD 0.9) | 64.1 ms (60.6–67.4, MAD 1.8) |
| Scroll: worst frame interval | 16.8 ms | 16.8 ms | 16.8 ms |
| Scroll: stutters (frames ≥ 2 intervals) | 0 | 0 | 0 |
| Scroll: average rate | 60.0 fps (60.0–60.0, MAD 0.0) | 60.0 fps (60.0–60.3, MAD 0.0) | 60.0 fps (60.0–60.3, MAD 0.0) |
| Scroll: median frame work | 0.6 ms (0.5–0.7, MAD 0.1) | 1.4 ms (1.1–2.4, MAD 0.1) | 1.4 ms (1.1–2.8, MAD 0.3) |
| Scroll: worst frame work | 12.1 ms (8.6–18.0, MAD 3.0) | 3.2 ms (2.2–13.1, MAD 0.9) | 3.7 ms (1.8–5.0, MAD 1.2) |

## Cold load timeline

### handsontable

| Step | Starts (ms) | Ends (ms) | Takes (ms) |
|---|---:|---:|---:|
| HTML arrived | 0.6 ms (0.5–0.8, MAD 0.1) |  |  |
| first script arrived | 6.9 ms (4.6–9.0, MAD 0.6) |  |  |
| last script before values arrived | 7.4 ms (6.7–9.2, MAD 0.3) |  |  |
| script start | 24.9 ms (22.6–26.7, MAD 1.2) |  |  |
| rows | 25.0 ms (22.7–26.8, MAD 1.1) | 25.9 ms (23.6–27.8, MAD 1.1) | 0.9 ms (0.9–1.6, MAD 0.0) |
| create grid | 26.0 ms (23.7–28.1, MAD 1.1) | 62.6 ms (56.4–71.1, MAD 1.8) | 35.9 ms (32.7–43.0, MAD 1.0) |
| first frame with values | 63.6 ms (57.6–72.2, MAD 1.8) |  |  |

### sheetwrite

| Step | Starts (ms) | Ends (ms) | Takes (ms) |
|---|---:|---:|---:|
| HTML arrived | 0.6 ms (0.5–0.8, MAD 0.1) |  |  |
| first script arrived | 6.8 ms (4.9–9.2, MAD 0.5) |  |  |
| script start | 21.5 ms (20.3–23.8, MAD 0.9) |  |  |
| skeleton | 21.5 ms (20.4–23.9, MAD 0.8) | 22.1 ms (20.9–29.5, MAD 1.2) | 0.6 ms (0.4–6.7, MAD 0.1) |
| engine load | 22.1 ms (20.9–29.5, MAD 1.2) | 39.1 ms (36.3–47.7, MAD 2.0) | 16.9 ms (15.4–18.2, MAD 1.0) |
| last script before values arrived | 32.4 ms (30.6–41.0, MAD 1.5) |  |  |
| rows | 32.7 ms (30.6–41.1, MAD 1.5) | 34.2 ms (32.0–42.6, MAD 1.6) | 1.4 ms (1.3–1.7, MAD 0.1) |
| row conversion | 34.2 ms (32.0–42.6, MAD 1.6) | 34.5 ms (32.2–43.1, MAD 1.6) | 0.4 ms (0.2–0.6, MAD 0.1) |
| protected ranges | 34.6 ms (32.3–43.1, MAD 1.6) | 34.8 ms (32.4–43.3, MAD 1.6) | 0.2 ms (0.0–0.2, MAD 0.0) |
| engine WASM arrived | 37.4 ms (34.9–45.7, MAD 1.9) |  |  |
| create grid | 39.1 ms (36.3–47.7, MAD 2.0) | 56.9 ms (52.6–65.4, MAD 3.0) | 17.5 ms (16.2–20.4, MAD 0.8) |
| first frame with values | 62.0 ms (56.8–69.9, MAD 3.1) |  |  |
| loading cover gone | 217.1 ms (197.1–231.7, MAD 9.2) |  |  |

### sheetwrite-after-mount

| Step | Starts (ms) | Ends (ms) | Takes (ms) |
|---|---:|---:|---:|
| HTML arrived | 0.6 ms (0.5–0.8, MAD 0.0) |  |  |
| first script arrived | 6.8 ms (4.9–7.4, MAD 0.3) |  |  |
| script start | 21.1 ms (19.5–23.0, MAD 0.5) |  |  |
| skeleton | 21.2 ms (19.5–23.1, MAD 0.6) | 22.9 ms (20.0–26.1, MAD 1.3) | 0.5 ms (0.4–4.9, MAD 0.1) |
| engine load | 22.9 ms (20.0–26.1, MAD 1.3) | 39.2 ms (35.2–43.3, MAD 1.4) | 16.2 ms (15.2–17.6, MAD 0.5) |
| rows | 33.2 ms (29.3–36.9, MAD 1.5) | 34.7 ms (30.7–38.2, MAD 1.7) | 1.4 ms (1.3–1.6, MAD 0.1) |
| last script before values arrived | 33.8 ms (29.5–37.0, MAD 2.0) |  |  |
| row conversion | 34.7 ms (30.7–38.2, MAD 1.7) | 35.0 ms (31.0–38.5, MAD 1.7) | 0.3 ms (0.2–0.5, MAD 0.1) |
| protected ranges | 35.1 ms (31.0–38.6, MAD 1.7) | 35.1 ms (31.1–38.7, MAD 1.6) | 0.1 ms (0.0–0.3, MAD 0.0) |
| engine WASM arrived | 37.6 ms (33.7–41.0, MAD 1.6) |  |  |
| create grid | 39.2 ms (35.2–43.3, MAD 1.4) | 56.6 ms (50.4–60.0, MAD 1.6) | 16.6 ms (15.2–17.9, MAD 0.5) |
| rules after mount | 56.6 ms (50.4–60.0, MAD 1.6) | 77.8 ms (70.7–84.2, MAD 1.9) | 21.5 ms (20.3–24.2, MAD 0.4) |
| first frame with values | 83.8 ms (76.4–90.3, MAD 1.7) |  |  |
| loading cover gone | 241.4 ms (226.8–251.3, MAD 5.1) |  |  |

## Files of one cold load (round 1)

### sheetwrite

| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |
|---|---|---:|---:|---:|
| /chunk-[hash].js | js | 3 | 6 | 4.9 |
| /chunk-[hash].css | css | 38 | 622 | 5.5 |
| /chunk-[hash].js | js | 250 | 1,006 | 7.3 |
| /chunk-[hash].js | js | 7 | 27 | 31.6 |
| /sheetwrite_wasm_bg.wasm | wasm | 421 | 1,329 | 36.3 |
| /chunk-[hash].js | js | 2 | 6 | 61.3 |
| /chunk-[hash].js | js | 2 | 6 | 61.4 |
| /chunk-[hash].js | js | 4 | 14 | 61.5 |
| /chunk-[hash].js | js | 2 | 5 | 61.8 |
| /chunk-[hash].js | js | 2 | 5 | 62.4 |
| /chunk-[hash].js | js | 4 | 14 | 62.5 |
| /chunk-[hash].js | js | 3 | 8 | 63.3 |
| /chunk-[hash].js | js | 9 | 28 | 63.7 |
| /chunk-[hash].js | js | 2 | 6 | 64.3 |
| 9 smaller files | — | 6 | 9 | — |

### sheetwrite-after-mount

| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |
|---|---|---:|---:|---:|
| /chunk-[hash].js | js | 3 | 6 | 4.9 |
| /chunk-[hash].css | css | 38 | 622 | 5.4 |
| /chunk-[hash].js | js | 250 | 1,006 | 7.7 |
| /chunk-[hash].js | js | 7 | 27 | 34.0 |
| /sheetwrite_wasm_bg.wasm | wasm | 421 | 1,329 | 39.2 |
| /chunk-[hash].js | js | 2 | 6 | 89.5 |
| /chunk-[hash].js | js | 2 | 6 | 89.5 |
| /chunk-[hash].js | js | 2 | 5 | 89.5 |
| /chunk-[hash].js | js | 4 | 14 | 89.6 |
| /chunk-[hash].js | js | 4 | 14 | 89.8 |
| /chunk-[hash].js | js | 2 | 5 | 96.5 |
| /chunk-[hash].js | js | 3 | 8 | 96.7 |
| /chunk-[hash].js | js | 2 | 6 | 99.7 |
| /chunk-[hash].js | js | 9 | 28 | 99.9 |
| 9 smaller files | — | 6 | 9 | — |

### handsontable

| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |
|---|---|---:|---:|---:|
| /chunk-[hash].css | css | 20 | 343 | 4.7 |
| /chunk-[hash].js | js | 3 | 6 | 5.0 |
| /chunk-[hash].js | js | 277 | 1,477 | 7.9 |
| 1 smaller files | — | 1 | 1 | — |
