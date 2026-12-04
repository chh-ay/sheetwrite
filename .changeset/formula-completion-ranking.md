---
"@sheetwrite/core": patch
---

Formula AutoComplete lists the functions real workbooks call most first. With every function in the engine, a rare function often came first and took Tab: `=S` then Tab gave `SEC(`. The list now puts the name typed in full first, then functions by how often the formulas of a sample of real workbooks call them, then longer names, then A to Z, so `=S` then Tab gives `SUM(`. `analyzeFormula` returns `completion.matches` in that order.
