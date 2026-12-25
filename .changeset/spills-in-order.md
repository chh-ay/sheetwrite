---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

Formulas beside spilled arrays always show the current value:

- A formula that reads an array showing `#SPILL!` follows it when the array gets room or loses it. It could keep the old value after an edit, after undo and after opening the workbook.
- Arrays whose size depends on the cells of other arrays, also through `OFFSET` and `INDIRECT`, are right after one calculation. Some showed old values or `#VALUE!` until the next edit. An edit in 2,000 rows of such arrays takes milliseconds instead of tenths of a second.
- A formula that uses one cell of a range, as `INDEX` does, no longer counts as a circular reference and shows 0 when another cell of that range reads it.
- In a circular reference through the cells of an array, the array keeps its values and the formula that closes the loop shows 0, as in Excel. With iterative calculation on, such a loop iterates.
