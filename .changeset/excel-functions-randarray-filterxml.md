---
"@sheetwrite/wasm": patch
---

Six more Excel functions, computed as Excel computes them, each loaded with its function family the first time a formula uses it:

- `RANDARRAY` spills random numbers, or whole numbers, between two bounds and draws again on every recalculation, as `RAND` does. A name that `LET` binds to it keeps one draw per recalculation, so `=LET(r,RANDARRAY(9),SUM(r)-SUM(r))` is 0.
- `ENCODEURL` encodes text for a URL as Excel does, byte by byte in UTF-8.
- `FILTERXML` returns the values an XPath 1.0 expression selects from XML text, one per row, reading numbers and TRUE and FALSE as Excel does. A saved workbook keeps every node where a function takes the whole result, so `TYPE(FILTERXML(...))` of several nodes is 64 in Excel too.
- `PHONETIC` returns `#N/A`, as Excel does for cells without furigana.
- `EUROCONVERT` converts between the euro and the currencies it replaced at their fixed rates, with Excel's rounding and triangulation. Like Excel's add-in function, it can be entered with any number of arguments; a count it cannot use gives `#VALUE!`.
- `USDOLLAR` formats a number as currency, as `DOLLAR` does.

`DOLLAR` and `FIXED` take Excel's edge cases: `DOLLAR(1,)` is `$1`, a negative amount that rounds to zero keeps its parentheses in `DOLLAR`, any number of places left of the point is accepted, and a result longer than 254 characters is `#VALUE!`. A number turned into text by `&` or a text function is written out in full up to 20 characters, as Excel does, so `=1E15&""` is `1000000000000000` and `=1E20&""` is `1E+20`. Text with a comma that is not a group separator, such as `1,5`, is no longer read as a number.
