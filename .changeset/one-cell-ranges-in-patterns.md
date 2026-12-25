---
"@sheetwrite/wasm": patch
---

A formula keeps its spill when formulas with a one-cell range such as `=A1:A1*2` and `=B8:B8*2` were typed before it. `=E7:F10*2` showed `#VALUE!` then, and in the opposite order the one-cell formulas could spill.
