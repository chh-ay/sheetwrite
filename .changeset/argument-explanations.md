---
"@sheetwrite/core": minor
---

Function Arguments and the argument guide say what each argument means, for all arguments of every built-in function: what it is, the values it takes and what happens when you leave it out. A new optional `description` in `FormulaArgumentMetadata` lets custom functions do the same.

- `listFunctions` returns the texts with the built-in functions, and `pairDescription` for the second argument of a pair such as `SUMIFS`'s `criteria_range, criteria`.
- For the last argument of `LET`, `MAP` and `SWITCH`, which follows arguments that repeat, both meanings are shown.
- Formula help lists the values of `AGGREGATE`'s `function_num`.
- The descriptions of `ASC`, `DBCS`, `LENB` and `CELL` no longer promise what these functions don't do.
