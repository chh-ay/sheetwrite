---
"@sheetwrite/wasm": patch
---

Formulas that read a spill now always calculate after it, on load and after an edit. With `=SEQUENCE(A1)*10` in C5 and `=SUM(C5#)` in F1, a third formula such as `=SEQUENCE(A1)*10/F1` used to divide by an old or unfinished total and kept that result.

- A formula that stops giving an array, for example because its source column was deleted, clears the cells it filled.
- A loop through the cells of a spill shows what Excel shows, and iterates when iterative calculation is on. `store.circularReferences()` lists it.
- `RAND`, `RANDBETWEEN` and `RANDARRAY` give a formula one result per recalculation, also when it has to run twice, and a custom function isn't called again with the same arguments.
