---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

Undo of a sort works when the sort freed the way for an array. A value stood in the way of `=SEQUENCE(3)`, and you sorted it away. Undo was then refused, because the array had filled its cells. The same goes for a sort by someone else that cuts through an array in your copy.
