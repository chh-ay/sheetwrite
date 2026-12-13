---
"@sheetwrite/wasm": patch
---

Recalculation is faster again on Safari and other JavaScriptCore hosts. Since every function computes by default, recalculation there was 3–8% slower, though no formula's path had changed. The evaluator now routes function calls outside the function that every cell reference, number and operator passes through.
