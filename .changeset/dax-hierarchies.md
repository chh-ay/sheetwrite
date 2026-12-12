---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Data model: hierarchies, as Power Pivot's. A hierarchy orders some columns of a model table into levels, such as Year, Quarter and Month. The store's `getHierarchies`, `setHierarchy` and `removeHierarchy` and the Hierarchies panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them: ticking one puts its levels on Rows. XLSX export writes them into Excel's data model with their members, Excel's PivotTable Fields lists and drills them, and import reads them back from Excel's files.
