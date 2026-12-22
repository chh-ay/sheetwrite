---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Table references work as in Excel, when typed and in XLSX files.

- `=SUM(Sales)`, `=Sales[#All]`, `=SUM(Sales[[Q1]:[Q4]])`, `=Sales[[#This Row],[Price]]` and combined sections such as `[[#Headers],[#Data],[Price]]` calculate. `=Sales[@Price]` also works in a cell beside its table.
- An exported file spells table references as Excel saves them, for example `Sales[[#This Row],[Price]]` for `[@Price]`, and an import shows them as Excel does.
- A table header may hold any character. In a formula, `'` goes before `[`, `]`, `#`, `'` and `@`, as in `=Sales[Qty '[kg']]`.
- Defined names follow a table or column that is renamed.
- **For code that calls the engine directly:** `formulasToXlsx`, `formulasFromXlsx` and `formulasForXlsxExport` take an optional last argument, `{ names, holder }`, with the names of the workbook's tables and the table that holds the formulas. `convertXlsxFormulas` and `exportXlsxFormulas` take both as required arguments.
