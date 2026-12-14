---
id: showcase-download-charts
issue: "none"
input: "**Download .xlsx** on the Charts showcase"
result: "none; record what Excel shows"
---

# The Charts showcase download

The [Charts showcase](https://www.sheetwrite.dev/showcases/charts/) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

1. On the Charts showcase, keep the chart type **Clustered Column - Line on Secondary Axis**, press **Data labels** and **Data table**, set the legend to **Top** and press **0 to 400, every 100**.
2. Press **Download .xlsx**. The export reports no warning.
3. Open `sheetwrite-charts.xlsx` and select the chart on sheet `Sales`.
4. Open **Chart Design › Change Chart Type**, then **Format Axis** on the left value axis.
5. Back on the showcase, set the chart type to **Filled Radar**, download again and open the second file.

Expected:

- Excel opens both files without a repair message.
- The first chart is the combo type: `North`, `South` and `West` as clustered columns, `Margin` as a line with markers on the secondary axis, whose labels read as percentages.
- It shows a value label on every point, a data table with legend keys under the plot, and the legend at the top.
- Format Axis shows the bounds 0 and 400 and the major unit 100.
- The second chart is a Filled Radar of the three regions, with no data table.
