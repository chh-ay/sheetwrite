---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Measures of the data model are DAX, the formula language of Excel's Power Pivot, so a measure from Excel works in Sheetwrite and its formula text is what Excel's data model holds. A measure can use `VAR`/`RETURN`, `'Table Name'[Column]`, the iterators `SUMX`, `AVERAGEX`, `MINX`, `MAXX` and `COUNTX`, `FILTER`, `ALL` and `ALLEXCEPT` over tables, `VALUES`, `DISTINCT`, `DISTINCTCOUNT`, `COUNTROWS`, `RELATED`, `DIVIDE` and `IN`, and `CALCULATE` with any filter on one column or a table expression, with DAX's row context and context transition. Values follow DAX, so an aggregate of no rows is BLANK and `BLANK()+1` is 1. Every function's results were checked against Excel's own data model.

Measures written in 0.7's cell formula subset are DAX already and keep working. Array arithmetic over columns is not DAX: write `=SUMPRODUCT(T[a],T[b])` as `=SUMX(T, T[a]*T[b])`. `getMeasureStatus` reports `syntax` for a formula that is not DAX or calls a function DAX does not have, and renaming a table, column or measure rewrites DAX references. The engine exports `checkDaxSyntax` and `renameDaxReference`.
