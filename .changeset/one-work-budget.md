---
"@sheetwrite/wasm": minor
---

A formula that would keep the page busy for minutes or hours ends in `#NUM!` after about a second of work, such as `=SMALL(B:B,A:A)` over full columns. The work is counted, not timed, so a formula gives the same result on every computer.

- One limit for the whole formula replaces separate ones for `LAMBDA` calls, matrix functions and functions called for each element of an array.
- The cell shows `#NUM!` also when the part that was too much stands inside `IFERROR` or `COUNT`: `=IFERROR(SUM(SMALL(B:B,A:A)),0)` is `#NUM!` and not 0. A formula that reads this cell can catch the error.
- The result preview in the formula bar uses the same count with a smaller limit, about 8 milliseconds. Past it, the line says that the formula is too large to calculate while typing, as for `=SUM(SQRT(A:A))` over full columns, and the cell calculates it when you commit. The preview now also shows sums of several million cells and arrays of more than 10,000 cells.
