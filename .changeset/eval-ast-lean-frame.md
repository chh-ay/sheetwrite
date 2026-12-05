---
"@sheetwrite/wasm": patch
---

Recalculation is faster again on Safari and other JavaScriptCore hosts: the evaluator routes function calls outside the function that every cell reference, number and operator passes through, which the analysis functions in the engine had made 3–7% slower.
