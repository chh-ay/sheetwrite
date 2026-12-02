---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/formula-assist": patch
---

Internal cleanup with no behaviour change: `SheetwriteErrorCode` and `SheetwriteErrorOperation` are now derived from `SHEETWRITE_ERROR_CODES` and `SHEETWRITE_ERROR_OPERATIONS`, and formula-assist reads column letters with core's `labelToCol`.
