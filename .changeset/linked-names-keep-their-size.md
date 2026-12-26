---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

Formulas read names of linked workbooks in full. If `Sales` stands for `A1:A100` in another workbook that has values in the first ten rows only, `ROWS([Budget.xlsx]!Sales)` is 100 again and not 10, and results that spill have all their rows.

`TRUE` and `FALSE` in capitals, as some programs write them into XLSX files, are read as they are. Before, both became `FALSE`. A cell with a boolean that is no boolean is refused, as one with a broken number is.
