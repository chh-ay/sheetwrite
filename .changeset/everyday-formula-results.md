---
"@sheetwrite/wasm": minor
"@sheetwrite/core": minor
---

More everyday formulas give Excel's result:

- `SUM`, `AVERAGE`, `COUNT` and the other aggregates skip text in a cell that `IF`, `CHOOSE`, `INDEX`, `XLOOKUP` or `LET` passes on: with the text "7" in B1, `=SUM(5,7,IF(TRUE,B1))` is 12. `COUNT` counts numbers typed as text and logical values in the call: `=COUNT("5",TRUE)` is 2.
- `YEARFRAC` is never negative, `TIME` and `DATE` take negative parts, and `HOUR`, `MINUTE` and `SECOND` round to the nearest second.
- `XLOOKUP` and `XMATCH` take match mode 3, a regular expression. `MATCH` reads only the sign of its match type, and modes given as a fraction round down.
- `LAMBDA` takes optional parameters in brackets: `=LAMBDA(a,[b],IF(ISOMITTED(b),a,a+b))(1)`. XLSX files keep them.
- `TEXTJOIN` takes turns with several delimiters, `REGEXEXTRACT` puts all matches in one row instead of a column, and `INDEX` gives a whole row of a calculated table with one index.
- `LARGE` and `AGGREGATE` 14 round a fraction up. The field number of `DSUM` and its relatives can be a fraction or `TRUE`.
- `FREQUENCY` ignores bins that are no numbers, `XIRR` takes dates before the first one and any first guess, and `FACTDOUBLE(-1)` is 1.
- `NEGBINOM.DIST` with a probability of 0 or 1 is `#NUM!`, `SUMX2MY2` and its relatives without a pair of numbers are `#DIV/0!`, `SHEETS` of a value is `#N/A`, `BYROW` without a `LAMBDA` is `#CALC!`, and `TYPE` of a `LAMBDA` is 128.
