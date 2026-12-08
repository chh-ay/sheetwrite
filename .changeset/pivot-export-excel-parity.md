---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

PivotTables group, sort, name and share caches as Excel does.

- A number grouping's last range takes its end: 0 to 8 by 2 makes `0-1`, `2-3`, `4-5`, `6-8` and `>8`. Over values that are not all whole, a range ends where the next starts (`0-2`, `2-4`).
- A sort by value in an item of a grouped field, such as the year 2027, now sorts by that item when the sort comes from an Excel file. A saved date or number grouping keeps its items in place in Excel, so the sort reads the item it names.
- Every saved value field has a name, its caption by default ("Sum of Units", "Sum of Units2"), so Excel heads its values. A Count Numbers field is captioned "Count of Units", as in Excel.
- PivotTables of one source with the same groupings and calculated fields are saved on one pivot cache, so a slicer connected to all of them filters all of them in Excel.
