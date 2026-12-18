---
"@sheetwrite/core": patch
---

A grid starts and writes faster. Measured with the cold-start benchmark (2,000 rows, 600 locked rows, two dropdown columns; medians of 15 rounds on one Linux laptop):

- Cells set in one transaction go to the engine together, and a write is checked only against the protected ranges on its rows. 3,000 cells in one `applyTransaction` take 33 ms instead of 79 ms, and 3,000 separate calls 59 ms instead of 84 ms.
- Writes stay as fast after many `setValidationRule` and `setProtectedRange` calls: the same 3,000-cell write takes 30 ms instead of 176 ms there.
- The loading skeleton, and an adapter's fallback, go in the frame that shows the values instead of fading out over 150 ms, so the sheet looks ready at 133 ms instead of 284 ms.
- The sheet tabs fill their bar right after the first frame, in a band kept at their height, so `createGrid` takes 30 ms instead of 38 ms. A pointer or focus that reaches the grid sooner fills the bar at once.
