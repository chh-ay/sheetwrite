---
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

Exporting a workbook no longer stops the engine when a cell holds a formula with hundreds of nested brackets. Excel refuses such a formula, so the file gets the cell's value, with a warning that names the formula.
