---
id: measures-pivot
alias: 12
issue: "#230"
input: "`test/fixtures/excel-checks/measures-model-pivot.xlsx`"
result: "none; record what Excel shows"
---

# A model pivot with measures (#230)

Sheet `Data` has the table `Orders` (`Region`, `Amount`) and, at D1, the model pivot `Revenue by region`: `Region` by sum of `Amount`, the measure `Revenue` (`=SUM(Orders[Amount])`) and the measure `Share` (`=[Revenue]/CALCULATE([Revenue], ALL(Orders[Region]))`). Excel keeps measures in its data model part, which Sheetwrite does not write, so the export warned "Pivot table Revenue by region was not written as a native pivot because a model pivot needs an Excel data-model binary; its current values were written as cells and it remains in Sheetwrite metadata".

1. Open the file.
2. Write down what D1:G6 show.
3. Open **Data › Relationships** and **Data › Data Model › Manage Data Model** (Power Pivot), if your Excel has it. Write down whether any table or measure is listed.

Expected:

- Excel opens the file without a repair message.
- The table `Orders` and its values are as in the input file.
- D1:G6 hold the pivot's values as plain cells: `Region`, `Sum of Amount`, `Revenue`, `Share`; East 180, 180, 27%; North 190, 190, 29%; South 95, 95, 15%; West 190, 190, 29%; `Total` 655, 655, 100%. The share cells use the `0%` format. Excel shows no PivotTable there, as in [`model-pivot`](model-pivot.md).
- No relationship or measure is listed in Excel.
