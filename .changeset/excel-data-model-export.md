---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": patch
---

XLSX export writes a workbook's data model as Excel's own, so Excel for Windows opens the file with its relationships in Manage Relationships and its measures in the data model, calculated by Excel. Export writes the `xl/model/item.data` part ([MS-XLDM]) with the tables that relationships, measures and model pivots use, a connection per model table, their hidden `_xlcn.` names and the `x15:dataModel` declaration. Measures are written as their DAX text. The writer is TypeScript and loads only for workbooks with a data model. When Excel could not load the model (a measure DAX cannot express, a key column with blanks or repeated values, a cell error, a name a file cannot hold, or other data connections), export keeps it in Sheetwrite metadata only, as before, and says why. Model pivots are still written as the cells of their current output. Import no longer reports the data model part as dropped. `@sheetwrite/core/codec` exports `numberFormatDateKind`.
