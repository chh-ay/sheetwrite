---
"@sheetwrite/wasm": minor
"@sheetwrite/core": minor
---

More numbers are Excel's:

- **`XIRR` and `IRR` with several right rates,** which happens when money is paid again after some has come back, give the rate that Excel gives. `=XIRR({-100,250,-140},{45000,45365,45730})` was -15% and is 65%. `=IRR({-100,230,-132},0.15)` was 10% and is 20%.
- **`IRR` can give up, as Excel does:** `#NUM!` after many heavy losses, such as `=IRR({-2753,-351,119})`, and `#DIV/0!` for some plans with hundreds of payments when the guess is far above the rate. For such a plan, give a guess near the rate that you expect.
- **`XIRR` refuses a guess** below 0 after a gain, and of 1 or more after a loss: `#NUM!`, as in Excel.
- **`CONVERT`** uses Excel's values for `mmHg` and a few other units, and treats prefixes of temperatures as Excel does.
- **Smaller ones:** `GAMMALN(1)` is exactly 0, `GAMMA.DIST(0,1,1,FALSE)` is `#NUM!`, and `WEIBULL.DIST(0,1,2,FALSE)` is 0.
