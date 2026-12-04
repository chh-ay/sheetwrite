---
id: measures-model
alias: 13
issue: "#230"
input: "`test/fixtures/excel-checks/measures-only-model.xlsx`"
result: "`measures-only-model-excel.xlsx`"
---

# Measures with no relationships through Excel (#230)

The workbook's data model has the measures `Revenue` and `Share` over the table `Orders`, and no relationships. They are in the Sheetwrite metadata sheet, which Excel keeps hidden.

1. Open the file.
2. Change B2 from 120 to 125.
3. Save as `measures-only-model-excel.xlsx`.

Expected: Excel opens and saves the file without a repair message. After import, Sheetwrite has the measures `Revenue` and `Share` with their formulas and home table `Orders`, and B2 is 125.
