---
id: text-percent-overflow
alias: 9
issue: "#433"
input: "none; type the formulas into a new workbook"
result: "none; record what Excel shows"
---

# TEXT with a percent code past the largest number (#433)

A percent sign multiplies the number by 100 before TEXT writes it. Near Excel's largest number, 9.99999999999999E+307 ([Excel specifications and limits](https://support.microsoft.com/en-us/office/excel-specifications-and-limits-1672b34d-7043-467e-8e27-269d656771c3)), that product no longer fits.

1. In a new workbook, type these formulas in A1:A3:
   - `=TEXT(9.99999999999999E+307,"0%")`
   - `=TEXT(-9.99999999999999E+307,"0.0%;(0.0%)")`
   - `=TEXT(1E+305,"0%%")`
2. Write down what each cell shows.

Expected: `#VALUE!` in all three cells. Microsoft 365 Excel showed `#VALUE!` in the 0.8.0 checks, not the `#NUM!` Excel gives a numeric result too large to show, and Sheetwrite returns `#VALUE!` too. The rule behind it is TEXT's 255-character limit: any TEXT result longer than 255 characters is `#VALUE!`, so `=TEXT(1E+305,"0%")` is `#VALUE!` as well, although its product still fits. If Excel shows text or another error, attach a screenshot to #433.
