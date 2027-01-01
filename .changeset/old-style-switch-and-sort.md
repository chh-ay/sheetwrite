---
"@sheetwrite/wasm": patch
---

Read `SWITCH` and `SORT` in XLSX files from an older Excel as Excel does. `=SUM(SWITCH(1,A1:A3,5,6))` from such a file compares only the cell of its own row, and Excel shows it as `=SUM(SWITCH(1,@A1:A3,5,6))`. Sheetwrite compared all three cells, which gave another sum and no error. In `SORT`, a calculated sort index or order such as `C1:C2*1` stays whole now. Workbooks that you imported before this version keep the old formula: import the XLSX file again.
