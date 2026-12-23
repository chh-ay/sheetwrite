---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Typing into a cell and pasting text read numbers, dates and amounts as Excel does, with the same rules as CSV files:

- `$4.50` gets Excel's currency format, which shows negative amounts in red and in parentheses.
- `0x10` stays text. Text with spaces around it, such as ` TRUE `, stays text in a General column.
- Numbers with more than 15 digits keep 15, as in Excel. Pressing Enter on an unchanged cell keeps its number exactly.
- A column's `numberLocale` counts everywhere: 1.5 opens as `1,5` in a German column, a paste and Replace read text in it, and `£5` in British, `¥500` in Japanese or `CHF 5` in Swiss columns are amounts.
- Enter on an editor whose text you didn't change no longer overwrites what someone else wrote in the cell meanwhile.
- A `currency` column keeps `59,00` as text instead of making it 5,900. A `date` column takes the dates Excel reads in the column's locale, so in US English `25/12/2026` and `2024-01-02T03:04` stay text.

Your own formula bar: `getActiveCellInput()` and `getCellInput()` give the text in the column's locale, and now that locale too. Pass it on, or `1,234` in a German column becomes 1234: `parseCellEntry(text, input.format, undefined, input.numberLocale)`.

**Breaking:** `parseCellEntry` replaces `parseCellInput`, `parseCellLiteralInput` and `parseCurrencyInput`. It returns what the cell stores and, in a `general` column, the number format that shows the entry as typed. It needs a loaded engine, so call `await initSheetwrite()` once before.

```ts
// before
const value = parseCellInput(text, "general");
const amount = parseCurrencyInput("$1,234.50");

// after
const { value, numberFormat } = parseCellEntry(text, "general");
const amount = parseCellEntry("$1,234.50", "currency").value;
```
