---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

- **Undo of a sort that freed the way for an array:** a value stood in the way of `=SEQUENCE(3)`, and you sorted it away. Undo was then refused, because the array had filled its cells. Now it works. The same holds for a sort by someone else that cuts through an array in your copy.
- **An array that a formula no longer has:** `=Pick` showed the cells of the name `Pick`, and you removed the name or undid it. The formula showed `#NAME?`, but the old values stayed in the cells beside it when the workbook had no other array. They go now.
