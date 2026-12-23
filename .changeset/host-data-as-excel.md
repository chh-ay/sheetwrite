---
"@sheetwrite/core": minor
"@sheetwrite/react": minor
"@sheetwrite/vue": minor
"@sheetwrite/svelte": minor
"@sheetwrite/wasm": minor
---

Texts in your data (`data`, or the pages of a data source) are read by the engine, with the rules of typed CSV columns. An amount such as `59,00` no longer turns into 5,900.

In a `number`, `currency` or `date` column:

| Text | Column | Before | Now |
|---|---|---|---|
| `59,00` | `currency` | 5,900 | text |
| `£5` | `currency` | 5 | text |
| `25/12/2026` | `date` | 25 December 2026 | text |
| `1899-04-28` | `date` | -247 | text, as Excel has no dates before 1900 |
| `1,234.50` | `number` | text | 1,234.5 |
| `12%` | `number` | text | 0.12 |
| `0x10` | `number` | 16 | text |

Texts are read as US English, whatever the column's `numberLocale`, because data from a server doesn't change with the reader. Pass numbers, `1234.5`, `2026-12-25` or `2026-12-25T09:30:00`; these read as before. An amount with a currency sign, commas or parentheses keeps 15 digits, as Excel does; a plain number keeps all.

A text that doesn't fit its column stays text and is reported once for the column, with an example and the cells: in the new grid event `data-problem` (`onDataProblem` in React and Svelte, `data-problem` in Vue), in the new store option `onDataProblem`, and as a console warning.

- AutoComplete also completes a text such as `£5`, which is now a text.
- The Data Validation dialog takes the numbers, dates and times that a cell takes, such as `10%` or `15-Jan-2026`.
- A cell typed as ` '59` keeps its apostrophe, as in Excel.

**Breaking:** `parseDateInput` is gone. Use the reader that cells use, after `await initSheetwrite()`:

```ts
// before
const serial = parseDateInput("2026-05-04");

// after
const { value } = parseCellEntry("2026-05-04", "date");
```
