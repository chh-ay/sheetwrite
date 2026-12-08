---
"@sheetwrite/xlsx": minor
---

XLSX export writes a pivot over the data model as a PivotTable over Excel's data model, so Excel for Windows lays it out from the model when it opens the file and refreshes it. Its values are the model's measures and Excel's implicit measures (Sum, Count, Average, Min, Max of a column), and a report filter that keeps one item or all of them is a page field. The pivot's current output is written as cells until Excel lays it out. A model pivot with settings Excel's model pivot cannot carry this way is still written as cells, with a warning. Import reads such a PivotTable back as the Sheetwrite pivot it came from, and a workbook opened from an Excel file with a data model writes its model and model connections again.
