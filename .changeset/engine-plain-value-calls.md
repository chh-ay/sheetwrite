---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/core": patch
---

Call the engine directly with plain values. `setSparseCells`, `setBlockCells` and `setColumnBlockCells` write cells with one string per cell, as `setSparseBlock` took them in 0.6, and `formulasToXlsx`, `formulasFromXlsx` and `arrayFormulaIndices` take a list of formulas and return every formula in input order. They build the UTF-8 buffers, offsets and UTF-16 ends that the raw `CellStore` methods and formula functions take; the raw calls stay as the low-level transport, and `packTexts` builds their text buffer. Core builds its block text and XLSX formula batches with the same functions.
