---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

- A cell that blocks a spill can be cut or dragged away. `=SEQUENCE(5)` in A1 with a value in A3 shows `#SPILL!`; moving A3 to D3 was refused, and now A1 spills, as in Excel.
- When another client sorts rows, or moves rows, columns or cells, in a sheet that is still loading, the rows that are not loaded here stay "loading" and are requested again. They used to turn into blank cells, which the next sort here could save over your data.
- Undoing a cut or a row move restores every range: `=SUM(A1:A3)` stays `=SUM(A1:A3)` after row 3 moves up one row and back. It used to become `=SUM(A1:A2)`.
- `moveCells` on the engine checks its limit of unsaved cells for both blocks before it changes anything.
