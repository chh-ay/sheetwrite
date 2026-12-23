---
"@sheetwrite/wasm": minor
---

Prices and balances come out as in Excel where a number lies a hair beside 0 or a whole number:

| Formula | Before | Now |
| --- | --- | --- |
| `=0.5-0.4-0.1` | -2.78E-17 | 0 |
| `=SUM(0.3,-0.1,-0.2)` | -2.78E-17 | 0 |
| `=INT(100*1.15)` | 114 | 115 |
| `=TRUNC(0.29*100,1)` | 28.9 | 29 |
| `=MOD(7,0.7)` | 0 | 4.44E-16 |
| `=MOD(1E16,7)` | 4 | `#NUM!` |

- A formula that ends in `+` or `-` gives 0 when almost nothing is left. `SUM`, `AVERAGE`, `AVERAGEA`, `SUBTOTAL` and `AGGREGATE` do the same with the last number they add. Parentheses around the formula keep the rest, as in Excel: `=(0.5-0.4-0.1)` is still -2.78E-17.
- `INT` and `TRUNC` read their number at 15 digits, as `ROUNDDOWN` already did.
- `MOD` gives the exact remainder, and `#NUM!` when the quotient is 1,125,900,000,000 or more.
- `SUBTOTAL` 1 and 101 average as `AVERAGE` does, to the last digit.
