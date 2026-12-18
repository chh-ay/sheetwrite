---
"@sheetwrite/wasm": patch
---

Text searches match Excel:

- `FIND` and `SEARCH` no longer return `#NUM!` for a long search: `FIND(REPT("b",2000),REPT("a",2001))` is `#VALUE!` and `FIND(REPT("a",3000)&"b",REPT("a",30000)&"b")` is 27001, as in Excel. `SEARCH` returns `#VALUE!` when it starts past the last character, as `SEARCH("","abc",4)` does in Excel.
- Wildcards follow Excel more closely: `?` matches one UTF-16 unit, so an emoji takes `??`; an empty cell matches no pattern, not even `*`, so `COUNTIF(A1:A9,"*")` no longer counts empty cells; and in `SEARCH`, `XLOOKUP` and `XMATCH` a `~` makes any next character literal (`"x~y"` finds `xy`) and a final `~` is dropped, while criteria such as `COUNTIF` keep reading `~` as before.
