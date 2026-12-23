---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": patch
"@sheetwrite/react": minor
"@sheetwrite/vue": minor
"@sheetwrite/svelte": minor
---

The number format alone decides how a cell reads what is typed, as in Excel. Before, a column's `type` decided too, and the two could disagree: a `text` column was General for Excel, and a `date` column without a format showed plain numbers.

- A cell or column in the Text format `@` keeps `007` as text, typed or pasted as plain text. It opens in the editor as `007`, without an apostrophe.
- Plain text from another app lands as if typed: each cell keeps its own font, fill and number format. Before, the paste cleared them. One difference from typing and from Excel stays: a formula from another app is stored as text and never runs.
- A typed percentage, amount or date gets its format in every General cell.
- An XLSX file keeps a column's number format when one of its cells has another one. Before, the column lost it, and its empty cells became General.
- A column's filter menu offers Text, Number or Date Filters by the rule we recorded in Excel: the kind with the most cells wins. Before, a value in many cells counted once, TRUE and FALSE counted as text, and so did errors.

**Breaking:** a column has no `type`, and the type `CellFormat` is gone. A column that still has one is refused with a message that says what to use. Workbooks and XLSX files that 0.8 saved are converted when they're opened: a `text` column gets the format `@` and a `date` column `m/d/yyyy`, if they had none. A `text` column with another format, such as `0.00`, now reads `007` as a number.

```ts
// Before
columns: [
  { key: "code", header: "Code", width: 80, type: "text" },
  { key: "day", header: "Day", width: 100, type: "date" },
]
data: { rowCount: 1, columns: { code: ["007"], day: ["2026-01-15"] } }
// After
columns: [
  { key: "code", header: "Code", width: 80, numberFormat: "@" },
  { key: "day", header: "Day", width: 100, numberFormat: "m/d/yyyy" },
]
data: { rowCount: 1, columns: { code: ["007"], day: ["2026-01-15"] }, columnTypes: { day: "date" } }
```

- **Texts that are numbers or dates:** `columnTypes` of the data or the `DataSource` names their columns, as `"number"` or `"date"`. A column of numbers doesn't need it. Any other word is refused with a message.
- **The simple columns of the framework adapters** keep `type`, as `"number"`, `"date"` or `"text"`. Use `"number"` with a `numberFormat` instead of `"currency"`, and leave `"general"` out.
- **`parseCellEntry(text, numberFormat, locale)`** no longer takes a type, and `getCellInput()` returns the cell's `numberFormat` in place of `format`.
- **`store.loadPage(sheet, page, protect, columnTypes)`** takes the page as one value, `{ start, columns, rows }`, the same one a `DataSource` returns.
- **On a phone,** the editor always opens the full keyboard, since any cell can take a formula. It showed the number pad in `number` and `currency` columns.
