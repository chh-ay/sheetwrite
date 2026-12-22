---
"@sheetwrite/queries": minor
"@sheetwrite/core": minor
"@sheetwrite/xlsx": patch
---

Power Query import no longer drops part of a query. A replacement value, culture, sort order, column list or any other argument that a saved query cannot hold now keeps the query as text and names the function in `unsupported`. Before, the query was imported without it and could give other rows than Excel.

More queries import: two columns that swap names, a join after a rename, a group total named after a renamed column, a filter on a logical column (`each [Paid]`), and joins to queries with names such as `type` or `#1 rates`.

- `PowerQueryImport` has a new `losses` list. It names imported queries that refresh differently in Sheetwrite than in Excel, for example a whole-number column, which Excel rounds. XLSX import reports each as a `query-loss` warning. A custom Power Query codec may leave the list out.
- Query filters have a new predicate, `{ kind: "isTrue", column }`, written `Paid is true` in the query panel.
- CSV and JSON sources may start with a byte order mark, which Excel's "CSV UTF-8" format writes.
- Semi and anti joins export as `Table.NestedJoin`, so Excel returns only the columns of the kept side.

Two results change to match Excel:

- `onError: "null"` also turns errors that the column already had into null.
- Mixed values in keys, `min` and `max` order as dates, date/times, numbers, logicals, then texts.
