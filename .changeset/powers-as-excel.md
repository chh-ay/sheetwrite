---
"@sheetwrite/wasm": patch
---

Powers give Excel's results: `=0^0` is `#NUM!` instead of 1, and an odd root of a negative number calculates, so `=(-8)^(1/3)` is -2 instead of `#NUM!`. `POWER` follows the same rule.

An empty cell counts as 0 in `IMPRODUCT`, so the product of a range of empty cells is 0 instead of 1.
