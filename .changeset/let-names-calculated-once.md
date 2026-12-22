---
"@sheetwrite/wasm": patch
---

`LET` calculates each name once, as Excel does:

- A `LET` inside a `LAMBDA` that is itself inside a `LET` kept the values of the first call: `LET(k,1,MAP({1,2,3},LAMBDA(n,LET(s,n*2,s+s))))` was 4, 4, 4 instead of 4, 8, 12, without an error.
- An array bound to a name is no longer calculated again at every use, so formulas that read it inside a `LAMBDA` are many times faster.
- Names that use an earlier name twice, step after step, no longer end in `#NUM!` after 14 steps, also in a `LET` inside another one.
