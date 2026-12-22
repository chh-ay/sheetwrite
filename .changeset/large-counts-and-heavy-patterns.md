---
"@sheetwrite/wasm": patch
---

`HYPGEOM.DIST` answers at once for any population: `=HYPGEOM.DIST(1E7,2E7,2E7,4E7,TRUE)` took over twelve seconds. It also keeps more exact digits, and gives 0 or 1 for more successes than the sample can hold, as Excel does, not `#NUM!`. `REGEXTEST`, `REGEXEXTRACT` and `REGEXREPLACE` have a limit on their work, so no pattern can freeze the page: one that would take too long is `#VALUE!`, as in Excel. `=REGEXTEST(A1,"(a{100}){100}b")` also took over twelve seconds and is now immediate, repeats up to `a{65535}` work, and ordinary searches take about half the time.
