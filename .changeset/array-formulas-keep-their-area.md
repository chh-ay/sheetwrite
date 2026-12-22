---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Array formulas entered in Excel with Ctrl+Shift+Enter keep their area. Before, `{=LINEST(…)}` or `{=TRANSPOSE(…)}` in one cell showed `#SPILL!` beside other values, and one over several cells spilled past them.

- The result fills exactly the formula's cells: it is cut off where the area is smaller, shows `#N/A` beyond the result, and one row, column or value repeats. In one cell it shows its first value.
- As in Excel, an edit that would change only part of such an array is refused with "You can't change part of an array.": typing, clearing, pasting, cutting and sorting in it, and inserting or deleting rows, columns or cells inside it. A table can't hold an array of several cells.
- A copied part of an array becomes an array of that size.
- XLSX import and export keep the area. The import warning that such a formula "was read as a dynamic array" is gone.
- **For hosts:** a formula value has an optional `array: { rows, cols }`, also as the third entry of a packed block's formula. An operation that writes one must write all cells of its area, the others empty.
- Undoing a cut that lands on part of its own cells restores only the cells beside them.
- An old-style formula in an XLSX file keeps Excel's result where `IFS` or `SWITCH` has a list as a condition, and where a function that takes one value gets a `LET` or `LAMBDA` name.
