---
id: chart-levels
alias: 15
issue: "#501"
input: "`test/fixtures/excel-checks/chart-levels-sheetwrite-export.xlsx`"
result: "`chart-levels-excel.xlsx`"
---

# Multi-level category labels (#501)

Sheet `Sales` holds A1:C5: `Region`, `Segment`, `Amount`; East, Retail, 10; (blank), Online, 7; West, Retail, 4; (blank), Online, 11. Its column chart `Amount by region and segment` reads the categories A2:B5. Its bar chart `One row of labels` reads the same cells with **Format Axis › Labels › Multi-level Category Labels** cleared (`c:noMultiLvlLbl`). Sheet `Orders` holds the table `Orders`, and sheet `Report` holds the PivotTable `Sales by segment` by region, then segment, in compact layout with subtotals, and a PivotChart of it. Its categories are a `c:multiLvlStrRef` over the PivotTable's row labels A3:A9, with the leaf items and regions in its cache. Sheet `Board` is a dashboard with only a chart over a pivot. No pivot item there writes the chart's points, so the export writes them under the chart, as a tabular pivot lays them out, and the chart's `c:multiLvlStrRef` reads those cells.

1. Open the file. Write down whether Excel shows a repair message.
2. On `Sales`, write down the labels of each chart's category axis, row by row, and whether **Multi-level Category Labels** is checked in Format Axis for each chart.
3. Select the column chart and open **Chart Design › Select Data**. Write down the **Horizontal (Category) Axis Labels**.
4. Change A4 from `West` to `North`. Write down the column chart's outer labels.
5. On `Report`, select the chart. Write down whether Excel shows the **PivotChart Analyze** tab, the chart's category labels row by row, and the column heights.
6. Select **PivotChart Analyze › Refresh**. Write down the labels and heights again.
7. On `Board`, write down the chart's category labels row by row, the column heights, and what Select Data shows for the axis labels.
8. Save as `chart-levels-excel.xlsx`.

Expected:

- Excel opens the file without a repair message.
- The column chart on `Sales` has two rows of labels: Retail, Online, Retail, Online on the first, and East and West once each on the second, centered under their two columns. Lines divide the categories and the two groups. Multi-level Category Labels is checked. Select Data shows `Sales!$A$2:$B$5` for the axis labels. After step 4, the outer labels are East and North.
- The bar chart has one row of labels, `East Retail`, `Online`, `West Retail`, `Online`, and Multi-level Category Labels is cleared.
- The chart on `Report` is a PivotChart: the PivotChart Analyze tab shows. It has Online, Retail, Retail, Online, Retail on the first row and East, North, West on the second; the columns are 7, 10, 6, 11, 4. No subtotal or grand total is a column. Refresh changes nothing.
- The chart on `Board` draws the same labels and columns as the chart on `Report`, from its cache. Select Data shows `#REF!` for the axis labels.
- After import, Sheetwrite has the two charts on `Sales` with the categories A2:B5, the bar chart with `axes.multiLevelLabels: false`, and the chart on `Report` over the pivot `by-segment`.
