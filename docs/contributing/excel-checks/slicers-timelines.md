---
id: slicers-timelines
alias: 26
issue: "#1480"
input: "none; build it in Excel as the steps say"
result: "`slicers-excel.xlsx`, then record what Excel shows for `slicers-sheetwrite.xlsx`"
---

# Excel slicers and timelines after a Sheetwrite save (#1480)

Microsoft's pages describe [slicers](https://support.microsoft.com/en-us/office/use-slicers-to-filter-data-249f966b-a9d5-4b0f-b31a-12651785d29d) and [timelines](https://support.microsoft.com/en-us/office/create-a-pivottable-timeline-to-filter-dates-d3956083-01be-408c-906d-6b140a5a8e18), but not what Excel does with a file that another application saved again. Sheetwrite keeps them as parts and renumbers the tables and sheets they name ([Excel slicers and timelines](/docs/import-export/kept-parts-and-round-trips/#excel-slicers-and-timelines)). Sheetwrite cannot write a slicer itself, so this check starts in Excel:

1. In a new workbook, type `Region`, `Date` and `Amount` in A1:C1, and in A2:C5 `North`, `1/5/2026`, `10`; `South`, `2/9/2026`, `20`; `North`, `3/14/2026`, `30`; `East`, `4/2/2026`, `40`. Select A1:C5 and select **Insert › Table**.
2. Select **Table Design › Insert Slicer**, check `Region`, and select North in the slicer.
3. Select the table and **Insert › PivotTable** on a new worksheet. Put `Region` in Rows and `Amount` in Values. Right-click a value and select **Show Values As › % of Grand Total**: Sheetwrite keeps such a PivotTable as a part, and it drops a slicer over a PivotTable that it writes anew.
4. Select the PivotTable, select **PivotTable Analyze › Insert Timeline** and check `Date`, then **PivotTable Analyze › Insert Slicer** and check `Region`. Select South in that slicer.
5. Move Sheet1 after the PivotTable sheet, so Excel's sheet numbers change in the Sheetwrite copy. Save as `slicers-excel.xlsx` and close it.
6. From the repository root, run `bun run build`, then:
   ```sh
   bun -e 'import { readFileSync, writeFileSync } from "node:fs"; import { fromXlsxWorkbook, initSheetwrite, toXlsxWorkbook } from "./packages/core/dist/index.js"; import { xlsxAddon } from "./packages/xlsx/dist/index.js"; await initSheetwrite({ addons: [xlsxAddon()] }); const onWarning = (w) => console.log(w.code, w.message); const [input, output] = process.argv.slice(1); writeFileSync(output, await toXlsxWorkbook(await fromXlsxWorkbook(readFileSync(input), { onWarning }), { onWarning }));' slicers-excel.xlsx slicers-sheetwrite.xlsx
   ```
7. Open `slicers-sheetwrite.xlsx` in Excel. Select East in the table's slicer, then select a month in the timeline.

Expected (Sheetwrite's answer):

- Step 6 prints no warning that names a slicer or a timeline.
- Excel opens the file without a repair message.
- Both slicers and the timeline are where step 5 left them, with North and South selected; the table shows the North rows only.
- In step 7, the table shows the East row only, and the PivotTable shows the month the timeline selects.

Record what differs, and attach `slicers-excel.xlsx`.
