---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Keep the workbook default font, as Excel does. XLSX import reads the font of Excel's Normal cell style (for example Aptos Narrow 11 from Excel 365, Arial 10, or 等线 11 and 宋体 11 from Chinese-locale Excel and WPS) into the new snapshot field `workbook.defaultFont` (`WorkbookFont`: `fontFamily` and `fontSize` in CSS pixels), and export writes it back as the Normal font and for every cell font without its own family or size, instead of Calibri 11. The grid draws cells without their own font, the headers and the editor in it, with fallbacks of close metrics for browsers that lack the font, and `Theme.font` stays the font of workbooks without one. Column widths are converted with the default font's digit width, so columns of a CJK workbook keep their width in Excel, and the default row height follows the font. Snapshots, sync and version history keep the field. A workbook without a default font still exports in Calibri 11.
