---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

- **Undo after someone else moved, inserted or deleted lines:** undoing your own moved rows, columns or cells could move the wrong ones and write over others without a message. Each step now follows the other person's edits. Where no exact place is left, for example because both moved the same rows, that step and the ones before it are given up, and the message says so.
- **Inserting cells above the sheet's last row** could push a name, note, rule or format past it, and the document could no longer be saved. As in Excel, a range now ends at the sheet's edge, a name that is pushed off reads `#REF!`, and a rule or format goes. A note, link or merged cell that would leave the sheet refuses the edit. The same goes for the last column.
- **Changed result: a range whose edge is a moved row or column.** When row 4 moves below row 6, `=SUM(A1:A4)` now becomes `=SUM(A1:A6)`, as in Excel; before, it became `=SUM(A1:A3)`. Formulas, names, print areas and chart series follow this rule.
