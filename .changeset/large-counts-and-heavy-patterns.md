---
"@sheetwrite/wasm": patch
---

`HYPGEOM.DIST` answers at once for any population: `=HYPGEOM.DIST(1E7,2E7,2E7,4E7,TRUE)` took over twelve seconds, and larger ones gave a wrong number after more than a minute. It also keeps more exact digits, and gives 0 or 1 for more successes than the sample can hold, as Excel does, not `#NUM!`.

`REGEXTEST`, `REGEXEXTRACT` and `REGEXREPLACE` can't freeze the page any more. A pattern that would take too long is `#VALUE!`, as in Excel, and all patterns of one recalculation share a limit of a few seconds. `=REGEXTEST(A1,"(a{100}){100}b")` took over twelve seconds and is now immediate, and repeats up to `a{65535}` work. `$` also matches before the line break that ends a text, and lines may end with a carriage return, both as in Excel. A few constructs that Excel reads differently, such as `\b{start}`, `(?R)` and `a**`, are now `#VALUE!` instead of a wrong match.
