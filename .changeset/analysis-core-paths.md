---
"@sheetwrite/wasm": patch
---

LET, function calls and formula parsing no longer pay for LAMBDA, REGEX and the analysis functions when a formula does not use them. The engine keeps that code out of line, checks a function argument's shape only when the parser could not, and records REGEX calls while it parses instead of scanning every stored formula's text.
