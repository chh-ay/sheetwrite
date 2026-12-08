---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": patch
---

The engine refuses the formulas Excel refuses at entry, as typed entry already did: a call of a built-in function with too few or too many arguments, an incomplete pair (`=COUNTIFS(A1:A9)`), or a value where a reference must be (`=COUNTIF(1,1)`, `=ROW({1})`). Such a formula behaves as one that does not parse: an API call or snapshot keeps it and its cell shows `#VALUE!`. XLSX import drops it and keeps the cell's saved value, and XLSX export writes the cell's value instead, each with the new `formula-loss` warning, as Excel removes such a formula from a workbook it opens. The rules come from the formula contract inventory, read by the engine's build and by formula help; `FormulaArgumentMetadata` gains `paired` and `refusesValues`. The inventory now matches Excel 16.0's entry rules for `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `IF`, `TEXTSPLIT`, `PROB`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, `SORTBY`, `AGGREGATE` and `COUNTBLANK`.
