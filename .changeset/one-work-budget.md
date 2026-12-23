---
"@sheetwrite/wasm": minor
---

A formula that would keep the page busy for minutes or hours ends in `#NUM!` after about a second of work, such as `=SMALL(B:B,A:A)` over full columns. The work is counted, not timed, so a formula gives the same result on every computer.

- One limit for the whole formula replaces separate ones for `LAMBDA` calls, matrix functions and functions called for each element of an array.
- `IFERROR` doesn't hide it: a formula past the limit never shows a partial result.
- The result preview in the formula bar uses the same count with a smaller limit. It now also shows sums of several million cells and arrays of more than 10,000 cells.
