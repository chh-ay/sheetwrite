---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

**A saved workbook that couldn't be opened again:** in 0.8.1, moving a row or column that was part of merged cells could save merges that overlap, and the file was then refused with "Merged regions may not overlap". It opens now. The first of the merges stays, each later one that overlaps a merge that stays is left out, and no cell loses its content. `validateWorkbookSnapshot` names the merges it left out in `repairs`, and opening the file logs them.

Reading and writing an `.xlsx` file work the same way: a merge that overlaps is left out, and `onWarning` names it. Before, the whole file was refused. Exporting a snapshot whose table had one row left for its header and its totals now warns about the corrected table too.

An edit that would make merges overlap is still refused.
