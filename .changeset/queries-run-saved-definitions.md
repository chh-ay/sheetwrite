---
"@sheetwrite/queries": minor
"@sheetwrite/wasm": patch
---

Queries run faster: over 10,000 and 100,000 rows, joins and groups take about a quarter less time, and filters 13% less. The WebAssembly file of `@sheetwrite/queries` is 12 KB larger, compressed.

`@sheetwrite/queries` now takes the same queries that a workbook can save, also when you run them without a workbook. What was allowed only there is refused:

| | Before | Now |
| --- | --- | --- |
| Conditions inside one another | 64 levels | 48 levels |
| Id or name of a column | any length | 1 to 255 characters |
| Text to compare with | any length | 32,767 characters, as many as a cell holds |
| Columns of a source | any number | 1 to 16,384 |
| A count of rows that also names a column, written as Power Query | wrote a query that Excel can't run | refused, as when you run it |

- **Accents in column names:** `é` as one character and `é` as a letter with an accent count as two names, as in the workbook's tables. A query with both columns was refused.
- **Power Query import:** a query whose web address holds a user name or a password, or is longer than 255 characters, stays text and is listed as unsupported. A workbook could not save it.
- A definition that is not valid fails with the diagnostic `definition`, also for a CSV delimiter, which had `csv-options`. A column id or name that is not allowed fails with `column-name`.
