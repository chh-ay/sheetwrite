---
id: model-relationships
alias: 6
issue: "#229"
input: "`test/fixtures/excel-checks/model-tables-input.xlsx`"
result: "`model-relationship-excel.xlsx`"
---

# Relationships from Excel's data model (#229)

The file has the tables `Orders` (`Customer`, `Amount`) and `Customers` (`ID`, `Region`).

1. Select **Data › Relationships › New**. Relate table `Orders`, column `Customer` to related table `Customers`, column `ID`. Select **OK**. Excel adds both tables to its data model.
2. Save as `model-relationship-excel.xlsx`.

Expected: Excel shows the relationship in **Data › Relationships** as active. After import, Sheetwrite has one relationship from `Orders[Customer]` to `Customers[ID]`.
