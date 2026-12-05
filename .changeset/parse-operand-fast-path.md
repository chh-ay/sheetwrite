---
"@sheetwrite/wasm": patch
---

Formula parsing is faster again: an operand without `%` or a call after it no longer passes through the code for values called as a LAMBDA, so the parser keeps it in registers instead of copying it through memory. Removing or renaming a sheet walks a formula for sheet-qualified defined names only when the formula may use a name.
