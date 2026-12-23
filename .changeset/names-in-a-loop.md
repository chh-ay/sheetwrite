---
"@sheetwrite/wasm": patch
---

A defined name with a `LAMBDA` that calls itself more than once and uses `OFFSET` or `INDIRECT` no longer freezes the page. With `Fib` defined as `=LAMBDA(n,IF(n<3,1,Fib(n-1)+Fib(n-2)+0*OFFSET($A$1,0,0)))`, `=Fib(15)` ran for minutes and is now 610 at once.
