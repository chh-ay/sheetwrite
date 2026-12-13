---
id: model-pivot
alias: 7
issue: "#229"
input: "`test/fixtures/excel-checks/model-sheetwrite-export.xlsx`"
result: "none; record what Excel shows"
---

# A Sheetwrite workbook with a model pivot (#229)

Sheetwrite related the same tables and added a model pivot at A8 (`Region` by sum of `Amount`). Sheetwrite cannot write Excel's data model, which is a known difference for 0.7.0. The export writes the pivot's current output as cells and keeps the pivot in Sheetwrite metadata (#495).

1. Open the file.
2. Write down A8:B12.
3. Open **Data › Relationships**.

Expected:

- Excel opens the file without a repair message.
- The tables and their values are as in the input file.
- A8:B12 hold `Region`, `Sum of Amount`; North 15; South 20; West 7; `Total` 42, as plain values: Excel shows no PivotTable there.
- Data › Relationships lists no relationship.
