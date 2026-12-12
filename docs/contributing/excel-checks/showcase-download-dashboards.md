---
id: showcase-download-dashboards
issue: "none"
input: "**Download .xlsx** on the Dashboards showcase"
result: "none; record what Excel shows"
---

# The Dashboards showcase download

The [Dashboards showcase](https://www.sheetwrite.dev/showcases/analysis/#dashboards) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

1. On the Dashboards showcase, press **Download .xlsx**. The export warns that the dashboard was written as a worksheet of its current values and charts, and that each slicer's values were written from the top left of its box.
2. Open `sheetwrite-dashboard.xlsx` and select sheet `Sales dashboard`.
3. Write down the KPI values, the slicer values, the pivot's cells and the chart's title, categories and column heights.
4. Select a slicer value's cell and a pivot cell. Write down whether Excel shows a slicer or the **PivotTable Analyze** tab.

Expected:

- Excel opens the file without a repair message.
- The KPI values, the slicer values and the pivot's values are plain cells with the values the page showed.
- The chart `Revenue by region` draws the same columns as the page.
- Excel shows no slicer and no PivotTable: the dashboard is static.
