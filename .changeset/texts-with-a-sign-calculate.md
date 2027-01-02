---
"@sheetwrite/wasm": minor
---

In `CellStore.edit` and `check`, a typed text that begins with `+`, `-` or `@` can be a formula, as in Excel. `+12+15` becomes `=+12+15`, and `@SUM(A1)` becomes `=SUM(A1)`.

- Numbers and operators alone always calculate, also in `writeCells` with `parseTexts`.
- Cells, functions and names calculate only if the workbook knows each of them. Otherwise the text stays as it was typed: `- milk`, `+abc`, `@anna`. From `writeCells` they need `parseTexts: { runFormulas: true }`. The same goes for a constant, as in `+TRUE`.
- A `+` directly before a row number, as in `+1:30`, makes no formula, because Excel refuses it. `-4:31` is a formula over the rows 4 to 31, as in Excel.
- What looks like a phone number, `+49-170-1234567`, calculates too. The answer then has a problem with the code `calculated-like-a-sum` and the severity `info`, with the cells.

Nothing behind a sign is refused. To keep such a text, give the cell the format Text, or write `{ "text": "+12+15" }`.
