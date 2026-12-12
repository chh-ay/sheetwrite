---
id: showcase-download-sort
issue: "none"
input: "**Download .xlsx** on the Sort showcase"
result: "none; record what Excel shows"
---

# The Sort showcase download

The [Sort showcase](https://www.sheetwrite.dev/showcases/data-tools/#sort) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

The orders have no header row in the cells: the page shows the column names as the grid's headers, and the file has none.

1. On the Sort showcase, press **Sort the view** (by revenue, largest first). Press **Download .xlsx** and save the file as `sort-view.xlsx`.
2. Reload the page. Press **Sort the cells** (by region A–Z, then revenue). Press **Download .xlsx** and save the file as `sort-cells.xlsx`.
3. Open `sort-view.xlsx`. Write down A1:F3 of sheet `Orders`. Select A1 and open **Data › Sort**. Write down the levels the Sort dialog shows.
4. Open `sort-cells.xlsx`. Write down A1:F3 of sheet `Orders`, and B1:B3 of sheet `Watch`.

Expected:

- Excel opens both files without a repair message.
- `sort-view.xlsx`: row 1 is still `ORD-1001`, Americas, Ana Ruiz, 4, $18.00, $72: the rows are in their original order. The file has the sort state A1:F40 by column F, largest first (`<sortState ref="A1:F40"><sortCondition ref="F1:F40" descending="1"/>`); write down whether the Sort dialog shows it as a level.
- `sort-cells.xlsx`: the rows are sorted by Region A to Z, then by Revenue, as on the page, and the Watch formulas read the new row 1, as Sheetwrite shows them.
