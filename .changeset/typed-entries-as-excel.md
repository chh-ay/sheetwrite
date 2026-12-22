---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Typing into a cell and pasting text read numbers, dates and amounts as Excel does, with the same rules as CSV files:

- `$4.50` gets Excel's currency format, which shows negative amounts in red and in parentheses.
- `0x10` stays text. Text with spaces around it, such as ` TRUE `, stays text in a General column.
- Numbers with more than 15 digits keep 15, as in Excel.

**Breaking:** `parseCellEntry` replaces `parseCellInput`, `parseCellLiteralInput` and `parseCurrencyInput`. It returns what the cell stores and, in a `general` column, the number format that shows the entry as typed. It needs a loaded engine, so call `await initSheetwrite()` once before.

```ts
// before
const value = parseCellInput(text, "general");
const amount = parseCurrencyInput("$1,234.50");

// after
const { value, numberFormat } = parseCellEntry(text, "general");
const amount = parseCellEntry("$1,234.50", "currency").value;
```
