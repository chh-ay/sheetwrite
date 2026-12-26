---
"@sheetwrite/wasm": patch
---

A conditional format with a formula of up to 8,192 characters now applies in any script. The engine counted bytes, so a long formula with accents or Chinese, Japanese or Korean text was saved but never applied.
