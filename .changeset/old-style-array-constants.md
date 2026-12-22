---
"@sheetwrite/wasm": patch
---

Read array constants in imported XLSX formulas as Excel does. `=SUM(COUNTIF(A1:A9,{4,6}))` from a workbook without dynamic arrays was imported as `=SUM(COUNTIF(A1:A9,@{4,6}))`. It counted only the 4s and showed no error. The same happened with `SUMIF`, `LARGE` and every other function around an array constant inside `SUM`. Workbooks that you imported before this version keep the wrong `@`: import the XLSX file again, or delete the `@` before the `{`.
