---
id: sort-quick-header
alias: 3
issue: "#353"
input: "`test/fixtures/excel-checks/sort-quick-header.xlsx`"
result: "`sort-quick-header-excel.xlsx`"
---

# Quick sort and the header row (#353)

Sort A to Z with one cell selected sorts the region around it, and Excel guesses whether the first row is a header.

1. On sheet `Header`, select A3. Select **Data › Sort A to Z**.
2. On sheet `TextOnly`, select A3. Select **Data › Sort A to Z**.
3. Save as `sort-quick-header-excel.xlsx`.

Expected, as Sheetwrite sorts:

- `Header`: `Name` and `Qty` stay in row 1, and the rows below are apple 1, fig 2, pear 3. A text row over numbers is a header.
- `TextOnly`: every row sorts, so A1:A4 is Lima, Oslo, Paris, Town. A text row over text is not a header.

If Excel keeps `Town` in row 1, write that down. Sheetwrite then follows Excel.
