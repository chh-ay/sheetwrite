---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

An XLSX file exported from a grid or store carries each formula's current value, as Excel writes it: numbers as they are, text with `t="str"`, booleans with `t="b"` and errors with `t="e"`. Protected View, file previews and readers that don't calculate, such as openpyxl with `data_only=True`, showed those cells empty before. A circular reference, which Sheetwrite shows as `#CYCLE!`, is written as 0 with no error, as Excel shows it, and a value still loading is left for Excel to calculate. Excel still recalculates the whole file when it opens it.

Sheets can be as tall as Excel's, 1,048,576 rows: `DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet` was 1,000,000, so a store refused an Excel sheet filled to its last row. A formula can read 4,194,304 range cells, four whole columns at that height, where it gave `#NUM!` past 1,000,000; `=SUM(A:A)` on a sheet of 1,048,576 rows returned `#NUM!` before. XLSX import and export accept 4,194,304 cells by default (`maxCells` was 1,000,000), with 256 MiB per ZIP entry and 512 MiB in total (64 and 256 MiB before), and a snapshot can hold 512 MiB of JSON (64 MiB before), so such a workbook also loads in a store. `maxXmlElements` now counts the elements held at once: a worksheet's rows are released as they are read, so a sheet of more than about 700,000 cells no longer fails on it. Importing 4,194,304 numbers and loading them in a store peaks at about 1.6 GB of memory.
