---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Data model: hierarchies, as Power Pivot's. A hierarchy orders some columns of a model table into levels, such as Year, Quarter and Month. The store's `getHierarchies`, `setHierarchy` and `removeHierarchy` and the Hierarchies panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them: ticking one puts its levels on Rows. XLSX export writes them into Excel's data model with their members, Excel's PivotTable Fields lists and drills them, and import reads them back from Excel's files.

The Measures, Calculated Columns and Hierarchies panels list their entries as the Name Manager lists names: selecting a row edits it, and its Remove icon deletes it. A hierarchy's levels move with Move Up and Move Down icons, new glyphs on the icon sheet. A list row without a second line now centres its name on its buttons, and a row without a leading icon starts its text at the row's padding.
