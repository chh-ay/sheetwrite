---
"@sheetwrite/wasm": patch
---

- Defined names can no longer stop the engine. A chain of about 2,500 names that each used the next, or fewer names with deeply nested formulas, ended with "Maximum call stack size exceeded". The formula that reads such a chain now shows `#NUM!`. The same holds for about 250 names that each use the one before inside `VSTACK`, `HSTACK`, `TOCOL`, `LINEST`, `FREQUENCY` or `GROUPBY`.
- Several hundred names that each use the one defined after it load at once. 600 of them took half a minute.
- A spill shrinks with the defined name it reads. When a name changed from three cells to one, `=Values` kept showing the other two values.
- `store.circularReferences()` also lists loops that only `OFFSET` or `INDIRECT` closes, so the warning and the status bar show them.
- `OFFSET` can start from a name for cells that hold the formula itself, as in Excel. `=SUM(OFFSET(Own,0,-2,1,1))`, where `Own` is the formula's cell, counted as a circular reference and showed 0.
- `=OFFSET(G4,0,0,4)` in G4 is a circular reference and shows 0, as in Excel, also when a filled cell would block its spill. It showed `#SPILL!`.
