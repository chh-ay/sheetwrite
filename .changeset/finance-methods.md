---
"@sheetwrite/wasm": minor
---

The finance functions calculate the way Excel does, so they have its last digits and give an error where it gives one:

- `RATE` takes the same steps as Excel's search. A long loan with many small payments can now give `#NUM!`, as `=RATE(1825,-7,10000)` does: that search takes more steps than Excel allows. For daily payments, a first guess of 0.01 helps: `=RATE(1825,-7,10000,0,0,0.01)`. For monthly and yearly payments, keep the default.
- `PMT`, `IPMT` and `PPMT` give `#NUM!` at a rate of -100% or below. `PPMT` keeps a principal that is tiny beside the payment, and `IPMT` and `PPMT` take a loan of less than one period.
- `PV`, `FV`, `EFFECT` and `NOMINAL` go through `1 + rate`, and lose the digits that Excel loses at a tiny rate.
- `TBILLEQ` gives `#NUM!` for a discount that leaves no price, `SYD` for a negative salvage, and `DB`, `DDB`, `VDB`, `ISPMT`, `MIRR` and `XNPV` for numbers too large to calculate with. `ACCRINT` gives `#VALUE!` for a text as its method.
