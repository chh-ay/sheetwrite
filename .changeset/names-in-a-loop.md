---
"@sheetwrite/wasm": patch
---

Defined names that use one another without end no longer freeze the workbook:

- **Names in a loop** did when one of them called another name or used `OFFSET` or `INDIRECT`, such as `Two` = `IF(One>1,One,4)` with `One` = `Two(2)+1`. Formulas that use such a name show an error, as in 0.8.1.
- **A `LAMBDA` that calls itself more than once** and used `OFFSET` or `INDIRECT` took minutes, also when it ends, such as `=LAMBDA(n,IF(n<3,1,Fib(n-1)+Fib(n-2)+0*OFFSET($A$1,0,0)))`. Now it calculates.
- **A `LAMBDA` that calls itself without end**, twice or through `MAP`, `REDUCE` or `MAKEARRAY`, shows `#NUM!` after a few milliseconds, not after up to several seconds.
