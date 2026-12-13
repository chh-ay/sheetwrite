---
id: autofill-series
alias: 18
issue: "#827, #824"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# AutoFill series that Excel's table does not list (#827, #824)

Excel's AutoFill table names `Qtr3`, `1st Period` and `text1, textA`. Sheetwrite generalises them; check these in a new workbook. For each, type the source, select it and drag the fill handle down four rows.

1. `A1` in D1 and `B1` in D2 (one column; select both). Sheetwrite: D3:D6 read `A2`, `B2`, `A3`, `B3`.
2. `Quarter 4` in F1. Sheetwrite: `Quarter 1`, `Quarter 2`, `Quarter 3`, `Quarter 4`.
3. `1 Apple` in G1. Sheetwrite: `2 Apple`, `3 Apple`… (a whole number and a space at the start count, as Excel 16.0.20625 does).
4. `Q4 2024` in H1. Sheetwrite: `Q4 2025`, `Q4 2026`… (the number at the end counts).
5. 2026-01-03 (a Saturday) in I1, drag down five rows, **Auto Fill Options › Fill Weekdays**. Sheetwrite: 2026-01-05 to 2026-01-09, Monday to Friday.

Record what Excel fills in each case.
