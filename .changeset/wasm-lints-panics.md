---
"@sheetwrite/wasm": patch
---

The engine has no `expect` or `panic!` left outside tests, so a broken invariant can no longer stop the engine and lose the workbook in it: each place returns a formula error, falls back to a value the invariant makes unreachable, or is written so the failure cannot happen.
