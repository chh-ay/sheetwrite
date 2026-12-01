---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Defined and table names follow Excel's rule: a name is refused only when it is a cell reference within Excel's sheet (`A1` to `XFD1048576`, or an R1C1 reference such as `R1C1`, `R` or `C`), so `Sales2026` and `XFE1` are valid names and `XFD1` is not. A name may also start with `\` and hold `.`, and has at most 255 characters. The store, the engine, the name box and Name Manager share the rule. The name box takes R1C1 references, goes to a row past a spreadsheet's last row by adding the rows it needs, as Excel's sheet always has 1,048,576 rows, and gives the grid the keys after Enter also when it is mounted outside the spreadsheet shell; so does the formula bar.
