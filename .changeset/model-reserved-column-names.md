---
"@sheetwrite/xlsx": patch
---

A data model whose table has a column named `ID`, `Key`, `Unique_Name`, `Member_Name`, `Member_Caption`, `Member_Value` or `Member_Unique_Name` now refreshes in Excel. Export names such a column's attribute relationship with a trailing `_`, as Excel does and as it already did for `Name`; before, Excel refused to refresh the model ("'ID' is one of the reserved words").
