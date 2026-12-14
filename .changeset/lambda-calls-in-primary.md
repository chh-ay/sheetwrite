---
"@sheetwrite/wasm": patch
---

Calling a LAMBDA is faster again: a named LAMBDA, a LET-bound one or `LAMBDA(…)(…)` runs in the engine's primary module, so a call no longer crosses into the lambda module and back several times. Ten thousand calls of a named LAMBDA take about 11% fewer instructions. These calls also compute before the lambda module has loaded; MAP, REDUCE, SCAN, BYROW, BYCOL, MAKEARRAY and ISOMITTED still load it.
