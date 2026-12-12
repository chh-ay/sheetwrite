---
"@sheetwrite/wasm": minor
---

Formulas take Excel's range operator between any two references and its trim references. `A1:A2:A3` covers the smallest range around its operands, here `A1:A3`, and either side of `:` can be a name, a union, an intersection or a call that returns a reference, as in `=SUM(A1:INDEX(A1:A9,3))` or `=SUM(pStart:A5)`. `A1:.A9`, `A1.:A9` and `A1.:.A9` leave out the empty rows and columns after, before or around a range's values, as `TRIMRANGE` does, but return a reference, so `=COUNTIF(C:.C,">1")` and `=ROW(C1.:C9)` work; a cell with a formula is not empty to them, even one that returns "". Both read, recalculate and write back as in Excel 16.0, and XLSX files store trim references as `_xlfn._TRO_TRAILING`, `_xlfn._TRO_LEADING` and `_xlfn._TRO_ALL`, which import reads back. Excel refuses a value on either side of `:` (`=SUM(A1:5)`), and so does entry. Before, these formulas did not parse.
