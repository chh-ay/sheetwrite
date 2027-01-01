---
"@sheetwrite/wasm": minor
---

In `CellStore.edit` and `check`, `writeCells` can read pasted texts as Excel does. With `parseTexts: true`, `"15%"` becomes 0.15 with a percent format, and `"1/15/2026"` becomes a date. Each text is read in the number language of its column.

- A text that starts with `=` becomes a formula only with `parseTexts: { runFormulas: true }`. Otherwise it stays a text.
- `{ "text": "007" }` stays as it is, also with `parseTexts`.
- A number format in `styles` decides how its text is read: `"1/2"` with `# ?/?` is 0.5 and not a date.
- A number holds 15 digits. If a text had more, such as a card number, the answer has the warning `lost-digits` with the cells, for `enterText` as well.

`values` has to be rows or a packed block. The grid doesn't use this yet.
