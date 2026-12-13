---
"@sheetwrite/xlsx": patch
---

XLSX import and export keep a pivot's Repeat All Item Labels (Excel 2010's `fillDownLabelsDefault`) and a field's own Repeat item labels (`fillDownLabels`). Blank Rows is written on the row fields only and reads back as the pivot's setting, and a pivot's Field Settings read back in axis order.
