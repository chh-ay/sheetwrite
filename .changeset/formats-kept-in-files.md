---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

Dates in Japanese, Chinese and Korean workbooks stay dates. Excel saves some of their formats only as a number (27 to 36 and 50 to 58). Sheetwrite showed such a date as a plain number and lost its format when it saved the file. Now it shows the date as English Excel does, and a cell keeps the number of its format. The import warns about a number that has no format, and keeps it, too.

If something in the hidden sheet with Sheetwrite's own data can't be read, only that entry is left out, and a warning names it. Before, one such entry lost everything in that sheet: the headers and keys of the columns, their languages, protected ranges and dashboards. A warning about lost protection always comes, also after the 64 that an import gives at most, and says in `lost` what is affected.

Validation rules that Excel's format can't hold come back from that sheet when Sheetwrite opens the file again: checkboxes, lists that also take other values, and lists of more than 255 characters. If another program has saved the file in between, the long lists are left out and named in a warning, because their cells may have moved. A rule that somebody deleted in Excel stays deleted, and a file no longer fails to open because a protected range ends below its last row.

After another program has saved the file, Sheetwrite takes more care with its own data. Notes, links, conditional formats and row groups that were all deleted there no longer come back. The columns of a table find their IDs by name, so a relationship in the data model still joins the right columns when a column was inserted or moved. Protected ranges stay on the cells they had, also in a sheet that Excel protects itself, and a warning names them, because the cells may have moved.
