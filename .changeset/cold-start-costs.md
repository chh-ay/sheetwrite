---
"@sheetwrite/core": patch
---

A grid starts and writes faster. Measured with the cold-start benchmark (2,000 rows, 600 locked rows, two dropdown columns; medians of 15 rounds on one Linux laptop):

- The grid shows its values without a fading cover; the sheet tabs appear on the next frame. The loading skeleton, or an adapter's fallback, goes in the frame that shows the values, so the sheet looks ready at 133 ms instead of 284 ms, and `createGrid` takes 30 ms instead of 38 ms. The tab bar of a one-sheet workbook keeps its height meanwhile, so nothing moves, and a pointer or focus that reaches the grid sooner fills it at once; a workbook with several sheets still shows its tabs with its first frame.
- Cells set in one transaction go to the engine together, and a write is checked only against the protected ranges on its rows. 3,000 cells in one `applyTransaction` take 33 ms instead of 79 ms, and 3,000 separate calls 59 ms instead of 84 ms.
- Writes stay as fast after many `setValidationRule` and `setProtectedRange` calls: the same 3,000-cell write takes 30 ms instead of 176 ms there.
