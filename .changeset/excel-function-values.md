---
"@sheetwrite/wasm": patch
---

More functions return Excel's values:

- ASC and DBCS return their text unchanged, as Excel does when the editing language is not a double-byte one.
- XNPV refuses a rate that is not positive, VDB depreciates a salvage above the cost in the first period, and SERIESSUM raises 0 to the power 0 as POWER does (`#NUM!`).
- BETA.INV and BETAINV refuse a probability of 1; PERCENTILE, QUARTILE and PERCENTRANK of a text cell, and PERCENTRANK.INC of a value outside the data, give Excel's errors.
- The coupon, discount, ACCRINT, ACCRINTM and PRICE functions accept a settlement at serial 0 or in early 1900 the way Excel does, and PRICEMAT and YIELDMAT refuse an issue after the settlement.
- EDATE, EOMONTH, WEEKNUM and ISOWEEKNUM agree with Excel on the serials before March 1900.
- An empty cell given alone where an array goes is `#VALUE!` to SUMPRODUCT, MODE, MODE.SNGL, MODE.MULT, WRAPCOLS, WRAPROWS, ARRAYTOTEXT and TEXTSPLIT; a text or logical value given directly to SUMPRODUCT counts as 0.
- TEXTBEFORE and TEXTAFTER of empty text match only an empty delimiter, ARRAYTOTEXT writes an empty cell as nothing in its strict format, and an error given to ARRAYTOTEXT stays an error.
- TEXT shows the `am/pm` code in capitals however it is written (`=TEXT(0.75,"h:mm am/pm")` is `6:00 PM`), while `A/P` keeps each letter's case.
