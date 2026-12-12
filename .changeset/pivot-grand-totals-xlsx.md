---
"@sheetwrite/xlsx": patch
"@sheetwrite/core": patch
---

PivotTable grand totals read and write as Excel means them. Excel writes its Grand Totals "On for Rows Only" (the Grand Total column at the right, no Grand Total row) as `rowGrandTotals="0"`, and "On for Columns Only" (the Grand Total row at the bottom, no Grand Total column) as `colGrandTotals="0"`. XLSX import and export had the two attributes the other way round, so a pivot from Excel with one of those choices showed the other one in Sheetwrite, and its output could show `#SPILL!` where the swapped total row ran past the sheet. A pivot's `rowTotals` and `columnTotals` keep their meaning; the docs of both now name the attribute Excel writes.

An XLSX file written by an earlier Sheetwrite has the two attributes swapped for a pivot that showed only one of its grand totals, so such a file now opens with the other one, as Excel opens it.
