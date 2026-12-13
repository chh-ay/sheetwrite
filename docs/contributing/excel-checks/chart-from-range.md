---
id: chart-from-range
alias: 20
issue: "#1420"
input: "sheet `chart-from-range` of `excel-checks-0.8.0.xlsx`"
result: "`excel-checks-0.8.0-excel.xlsx`"
---

# Categories and series of an inserted chart (#1420)

When Excel inserts a chart from a selection, it splits the selection into categories, series names and values, and [puts the longer side of the data on the horizontal axis](https://support.microsoft.com/en-us/excel/change-how-rows-and-columns-of-data-are-plotted-in-a-chart). Sheetwrite splits it this way:

- A blank top-left cell makes the first row and the first column labels.
- Otherwise the leading columns whose cells under the first row are text or dates are the categories, one level each, and the first row names the series when its cells are text or dates. Numbers under a text header, such as years, are a series.
- With more rows than columns of values each column is a series; otherwise each row is.
- Ranges selected together with Ctrl are one table when they have the same rows (their columns in selection order) or the same columns (their rows in that order).

On sheet `chart-from-range` of `excel-checks-0.8.0.xlsx`, select each range, then **Insert › Charts › Column › Clustered Column**:

1. A9:C20 (Date, Units, Revenue, with dates in A10:A20). Sheetwrite: the series Units and Revenue, named by B9 and C9, over the categories A10:A20.
2. E9:H13 (Region, Store, Units, Revenue). Sheetwrite: the series Units and Revenue over two levels of categories, E10:F13.
3. J9:L13 (Year, Units, Revenue, with years as numbers). Sheetwrite: three series, Year, Units and Revenue, and no category range.
4. N9:O13 (N9 blank, years under it, Units beside them). Sheetwrite: the series Units over the categories N10:N13.
5. Q9:U11 (Region, Q1 to Q4; North and South). Sheetwrite: the series North and South, one per row, named by Q10 and Q11, over the categories R9:U9.
6. W9:W20, then hold Ctrl and select Y9:Y20 and AA9:AA20 (Date, Units and Revenue of W9:AA20, without Store and Cost). Sheetwrite: the series Units and Revenue, named by Y9 and AA9, over the categories W10:W20.

Save as `excel-checks-0.8.0-excel.xlsx`. `bun scripts/excel-checks-read.ts` compares each chart's series names, categories and values with the ones Sheetwrite inserts. Where a chart differs, record what **Chart Design › Select Data** shows for it.
