# Excel checks

Some behavior of Sorting (#353), table relationships (#229), saved queries (#227), number formats (#433, #799), external links (#226), measures (#230), dashboards (#231), multi-level category labels (#501), the series of an inserted chart (#1420), the status bar's totals (#1438), the default PivotTable style (#1462), implicit intersection (`@`) and formula coercion that Microsoft's function pages don't state can only be confirmed in desktop Excel. Sheetwrite wrote every input file below; none of them was saved by Excel. `scripts/excel-check-fixtures.ts` writes the input files of checks 7, 10 to 16 with the full engine, through the same XLSX export a user runs. Run the checks in one sitting with Microsoft 365 Excel for Windows or Mac, en-US locale.

For each check, save the result file under the name given and attach it to the issue in a comment. A test then compares the file with Sheetwrite's result. When a result differs from the expected one, also write down what Excel showed.

| # | Issue | Input file | Result to attach |
|---|---|---|---|
| 1 | #353 | `packages/xlsx/test/fixtures/excel-sort-order-input.xlsx` | `excel-sort-order-result.xlsx` |
| 2 | #353 | `packages/xlsx/test/fixtures/excel-sort-formulas-input.xlsx` | `excel-sort-formulas-result.xlsx` |
| 3 | #353 | `test/fixtures/excel-checks/sort-quick-header.xlsx` | `sort-quick-header-excel.xlsx` |
| 4 | #353 | `test/fixtures/excel-checks/sort-table-sheetwrite.xlsx` | none; record what Excel shows |
| 5 | #353 | `test/fixtures/excel-checks/sort-range-input.xlsx` | `sort-range-excel.xlsx` |
| 6 | #229 | `test/fixtures/excel-checks/model-tables-input.xlsx` | `model-relationship-excel.xlsx` |
| 7 | #229 | `test/fixtures/excel-checks/model-sheetwrite-export.xlsx` | none; record what Excel shows |
| 8 | #227 | `test/fixtures/excel-checks/power-query-csv.xlsx` | `power-query-csv-excel.xlsx` |
| 9 | #433 | none; type the formulas into a new workbook | none; record what Excel shows |
| 10 | #226 | `test/fixtures/excel-checks/links-sheetwrite-export.xlsx` and `Budget.xlsx` | `links-excel.xlsx` |
| 11 | #226 | `test/fixtures/excel-checks/links-sheetwrite-export.xlsx` | none; record what Excel shows |
| 12 | #230 | `test/fixtures/excel-checks/measures-model-pivot.xlsx` | none; record what Excel shows |
| 13 | #230 | `test/fixtures/excel-checks/measures-only-model.xlsx` | `measures-only-model-excel.xlsx` |
| 14 | #231 | `test/fixtures/excel-checks/dashboard-sheetwrite-export.xlsx` | none; record what Excel shows |
| 15 | #501 | `test/fixtures/excel-checks/chart-levels-sheetwrite-export.xlsx` | `chart-levels-excel.xlsx` |
| 16 | #799 | `test/fixtures/excel-checks/number-format-unsure.xlsx` | `number-format-unsure-excel.xlsx` |
| 17 | #821 | none; type the values into a new workbook | none; record what Excel shows |
| 18 | #827, #824 | none; type the values into a new workbook | none; record what Excel shows |
| 19 | #926 | none; type the values into a new workbook | none; record what Excel shows |
| 20 | #1420 | sheet `20 Chart from range` of `excel-checks-0.7.0.xlsx` | `excel-checks-0.7.0-excel.xlsx` |
| 21 | #1438 | none; type the values into a new workbook | none; record what Excel shows |
| 22 | #1438 | none; type the values into a new workbook | none; record what Excel shows |
| 23 | none | `excel-checks-0.7.0.xlsx`, then a new workbook | `cached-values-excel.xlsx` |
| 24 | #1462 | none; type the values into a new workbook | none; record what Excel shows |
| 25 | none | sheet `25 Coercion` of `excel-checks-0.7.0.xlsx`, then a new workbook | `excel-checks-0.7.0-excel.xlsx`; record whether Excel refuses each formula of step 2 |
| 26 | #1480 | none; build it in Excel as the steps say | `slicers-excel.xlsx`, then record what Excel shows for `slicers-sheetwrite.xlsx` |
| 27 | #1480 | none; build it in Excel as the steps say | `query-table-excel.xlsx`, then record what Excel shows for `query-table-sheetwrite.xlsx` |
| 28 | none | a workbook you export from Sheetwrite | `implicit-intersection-excel.xlsx` |

## All checks in one workbook

`bun scripts/excel-checks-workbook.ts` writes `excel-checks-0.7.0.xlsx` with the full engine, through the same export. It has a Start sheet and one sheet per check on this page, plus #605's GROUPBY blank keys, whether a spilling formula Sheetwrite wrote still spills in Excel, and what a formula that reads an empty cell holds: the cell, a spilled element over an empty cell, and COUNT, ISBLANK and COUNTBLANK of the formula cell. Each sheet holds its steps (at most five, and none where Excel computes the answer when the file opens), its inputs, and a results block: what is compared, Sheetwrite's answer, an "Excel shows" formula, and "Same?". Sheetwrite's answer is its own value of the same formula after Sheetwrite did the same steps.

Open the file in Excel, do the steps, save it as `excel-checks-0.7.0-excel.xlsx` and attach it to the release tracker. `bun scripts/excel-checks-read.ts excel-checks-0.7.0-excel.xlsx` then prints Sheetwrite's answer against Excel's for each check. It also compares the sort state, data model, links, query and charts Excel saved with the ones Sheetwrite writes, and imports the saved file with Sheetwrite where a check says what the import must keep.

The workbook leaves out the steps that need a second file or a reopened workbook: check 8's look at the Power Query editor and its reopen, check 10's update from `Budget.xlsx` (steps 5 to 7), and check 15's PivotChart Refresh. Check 6 needs Excel for Windows.

## The compatibility checks in Excel

The expected values of the compatibility checks, which the Evidence vault on the interoperability showcase counts, come from Sheetwrite's own check generator (`scripts/conformance/generate.ts`), not from Excel. A pass shows that Sheetwrite agrees with the generator's reading of the cited source. This workbook records what Excel answers for the same formulas.

`bun run compatibility:excel:workbook` writes `excel-formula-checks.xlsx` through Sheetwrite's XLSX export. Each formula check that applies has its own sheet, `Case0001` on, with its inputs and its formula in the cells the check names, so a formula such as `ROW(A2)=2` reads the same cells as in Sheetwrite's run. The first sheet, `Checks`, lists each check: its ID, its sheet, its inputs, its formula as text, the expectation the generator wrote, and an "Excel result" formula that reads the check's cell. The file holds no results, and it asks Excel to calculate the whole workbook when it opens. It leaves out the checks that call `SHEET`, because they expect their sheet to be the first one, and the command lists them.

1. Close every other workbook. All open workbooks use the calculation settings of the first one Excel opens ([How Excel determines the current mode of calculation](https://learn.microsoft.com/en-us/troubleshoot/microsoft-365-apps/excel/current-mode-of-calculation)), and four checks need this workbook's iterative calculation.
2. Open `excel-formula-checks.xlsx` in Microsoft 365 Excel for Windows or Mac, en-US locale. If it opens in Protected View, select **Enable Editing**, so that Excel calculates it.
3. Wait until the status bar no longer shows **Calculating**. Every row of the "Excel result" column then shows a value.
4. Save it as `excel-formula-checks-excel.xlsx`, in the Excel Workbook format, and attach it to the release tracker.

`bun run compatibility:excel:read excel-formula-checks-excel.xlsx` reads the result Excel saved in each check's cell. It refuses a file that Excel did not save, or saved before calculating. It finds each check by the ID and formula on the `Checks` sheet, so a file written for an older test set still records the checks that did not change, and it lists the others. It prints each check whose Excel result differs from Sheetwrite's result or from the generated expectation, with the three values, and writes Excel's results as an `excel-desktop` capture to `test-results/conformance/`. Excel's text for the date check comes from `TEXT` with the check's number format, because a file holds no displayed text.

## 1. Sort order (#353)

The file holds the cases of the sort-order tests, one column each, on the sheets `Ascending` and `Descending`.

1. On sheet `Ascending`, for each column from A to I, select only its filled cells: A1:A4, B1:B3, C1:C44, D1:D4, E1:E5, F1:F2, G1:G3, H1:H3, I1:I8.
2. Select **Data › Sort**. If Excel asks, choose **Continue with the current selection**.
3. Clear **My data has headers**. Sort by that column, on **Cell Values**, **A to Z** (**Smallest to Largest**).
4. Do steps 1 to 3 on sheet `Descending` with **Z to A** (**Largest to Smallest**).
5. Save as `excel-sort-order-result.xlsx`.

Expected: each column is in the order that `packages/wasm/src/sort_order_tests.rs` expects. Text compares without case, apostrophes and hyphens are skipped, errors come after `FALSE` and `TRUE`, and blank cells are last in both directions.

## 2. Formulas that move with a sort (#353)

1. Select A1:B5. Select **Data › Sort**. If Excel asks, choose **Continue with the current selection**.
2. Clear **My data has headers**. Sort by **Column A**, **Cell Values**, **Smallest to Largest**. Select **OK**.
3. Save as `excel-sort-formulas-result.xlsx`.

Expected:

| Row | A | B formula |
|---|---|---|
| 1 | 1 | `=$A$1+Sheet1!A3` |
| 2 | 2 | `=A1+1` |
| 3 | 3 | `=A3*10` |
| 4 | 4 | `=SUM(A4:A4)` |
| 5 | 5 | `=A5*A$1` |

D1 keeps `=A1*2` and shows 2.

## 3. Quick sort and the header row (#353)

Sort A to Z with one cell selected sorts the region around it, and Excel guesses whether the first row is a header.

1. On sheet `Header`, select A3. Select **Data › Sort A to Z**.
2. On sheet `TextOnly`, select A3. Select **Data › Sort A to Z**.
3. Save as `sort-quick-header-excel.xlsx`.

Expected, as Sheetwrite sorts:

- `Header`: `Name` and `Qty` stay in row 1, and the rows below are apple 1, fig 2, pear 3. A text row over numbers is a header.
- `TextOnly`: every row sorts, so A1:A4 is Lima, Oslo, Paris, Town. A text row over text is not a header.

If Excel keeps `Town` in row 1, write that down. Sheetwrite then follows Excel.

## 4. A table sorted in Sheetwrite opens sorted (#353)

Sheetwrite sorted the body of table `Fruit` by `Qty`, largest first, and exported the file.

1. Open the file.
2. Open **Data › Sort** with a cell of the table selected.

Expected:

- Excel opens the file without a repair message.
- The rows are kiwi 5, pear 3, fig 2, apple 1.
- The filter button on `Qty` shows a descending sort.
- The Sort dialog shows one level: `Qty`, **Cell Values**, **Largest to Smallest**.

## 5. A range sorted in Excel (#353)

1. Select A1:B5. Select **Data › Sort**. Keep **My data has headers** selected.
2. Sort by `Name`, **Cell Values**, **A to Z**. Select **OK**.
3. Save as `sort-range-excel.xlsx`.

Expected: the rows are apple, fig, kiwi, pear, under the header row. After import, Sheetwrite keeps this order and applies no view sort, and an export writes Excel's sort state back.

## 6. Relationships from Excel's data model (#229)

The file has the tables `Orders` (`Customer`, `Amount`) and `Customers` (`ID`, `Region`).

1. Select **Data › Relationships › New**. Relate table `Orders`, column `Customer` to related table `Customers`, column `ID`. Select **OK**. Excel adds both tables to its data model.
2. Save as `model-relationship-excel.xlsx`.

Expected: Excel shows the relationship in **Data › Relationships** as active. After import, Sheetwrite has one relationship from `Orders[Customer]` to `Customers[ID]`.

## 7. A Sheetwrite workbook with a model pivot (#229)

Sheetwrite related the same tables and added a model pivot at A8 (`Region` by sum of `Amount`). Sheetwrite cannot write Excel's data model, which is a known difference for 0.7.0. The export writes the pivot's current output as cells and keeps the pivot in Sheetwrite metadata (#495).

1. Open the file.
2. Write down A8:B12.
3. Open **Data › Relationships**.

Expected:

- Excel opens the file without a repair message.
- The tables and their values are as in the input file.
- A8:B12 hold `Region`, `Sum of Amount`; North 15; South 20; West 7; `Total` 42, as plain values: Excel shows no PivotTable there.
- Data › Relationships lists no relationship.

## 8. A saved query refreshes in Excel (#227)

The file has the query `People`, which reads `test/fixtures/excel-checks/people.csv` from the `develop` branch on GitHub over HTTPS, and its output table `People`.

1. Open the file. If Excel shows a security bar, select **Enable Content**.
2. Open **Data › Queries & Connections**. Right-click `People` and select **Edit**. Close the Power Query editor without changes.
3. Select **Data › Refresh All**. If Excel asks for the access level of the web source, choose **Anonymous** and **Connect**; for a privacy level, choose **Public**.
4. Save, close and open the file again in Excel.
5. Save as `power-query-csv-excel.xlsx`.

Expected:

- Step 2: `People` is listed and its M opens in the Power Query editor.
- Step 3: the table `People` refreshes without an error and shows `Name` and `Age` with Ana 34, Ben 27, Chloe 41.
- Step 4: the query and the table are still there.
- After import with the query codec, Sheetwrite still has query `People` bound to table `People`.

## 9. TEXT with a percent code past the largest number (#433)

A percent sign multiplies the number by 100 before TEXT writes it. Near Excel's largest number, 9.99999999999999E+307 ([Excel specifications and limits](https://support.microsoft.com/en-us/office/excel-specifications-and-limits-1672b34d-7043-467e-8e27-269d656771c3)), that product no longer fits.

1. In a new workbook, type these formulas in A1:A3:
   - `=TEXT(9.99999999999999E+307,"0%")`
   - `=TEXT(-9.99999999999999E+307,"0.0%;(0.0%)")`
   - `=TEXT(1E+305,"0%%")`
2. Write down what each cell shows.

Expected: `#NUM!` in all three cells, the error Excel gives a result too large to show ([How to correct a #NUM! error](https://support.microsoft.com/en-us/office/how-to-correct-a-num-error-f5193bfc-4400-43f4-88c4-8e1dcca0428b)). Sheetwrite returns `#NUM!` for these cells. If Excel shows text or another error, attach a screenshot to #433.

## 10. External links from a Sheetwrite workbook (#226)

Sheet `Report` reads the workbook `Budget.xlsx`: B1 is `=[Budget.xlsx]Annual!C10`, B2 is `=SUM([Budget.xlsx]Annual!C10:C11)` and B3 is `=[Budget.xlsx]Annual!C10*2`. Sheetwrite saved the values 1200 for C10 and 300 for C11 with the link. `Budget.xlsx` holds newer values: 1500 in C10 and 500 in C11.

1. Copy `links-sheetwrite-export.xlsx` to an empty folder. Do not copy `Budget.xlsx` yet.
2. Open the file. If Excel shows a security bar about links, leave it closed and do not select **Enable Content**.
3. Write down B1:B3.
4. Select **Data › Queries & Connections › Edit Links**. Write down the sources and their status. Close the dialog.
5. Close the file without saving. Copy `Budget.xlsx` into the same folder.
6. Open `links-sheetwrite-export.xlsx` again. Select **Data › Queries & Connections › Edit Links**, select `Budget.xlsx` and **Update Values**. Close the dialog.
7. Save as `links-excel.xlsx` in the same folder.

Expected:

- Excel opens the file without a repair message.
- Step 3: B1 shows 1200, B2 1500 and B3 2400, the saved values.
- Step 4: Edit Links lists `Budget.xlsx` and `Prices.xlsx`.
- Step 6: B1 shows 1500, B2 2000 and B3 3000.
- After import, Sheetwrite has a link `Budget.xlsx` with the values 1500 in C10 and 500 in C11, and B1:B3 show 1500, 2000 and 3000.

## 11. A link Sheetwrite added for a book a formula names (#226)

B4 of the same file is `=[Prices.xlsx]List!B2`. The workbook had no link for `Prices.xlsx`, so Sheetwrite's export added one without values, as Excel does when a formula names a closed workbook.

1. Open `links-sheetwrite-export.xlsx` from a folder that holds no `Prices.xlsx`. Do not enable content.
2. Write down B4 and its formula in the formula bar.
3. Select **Data › Queries & Connections › Edit Links**, select `Prices.xlsx` and **Check Status**. Write down the status.

Expected: the formula still names `Prices.xlsx` and sheet `List`; Excel may show the folder path in front of the book name. B4 shows `#REF!`, as in Sheetwrite, because the link has no saved values. Edit Links lists `Prices.xlsx`, and Check Status reports that the source is not found.

## 12. A model pivot with measures (#230)

Sheet `Data` has the table `Orders` (`Region`, `Amount`) and, at D1, the model pivot `Revenue by region`: `Region` by sum of `Amount`, the measure `Revenue` (`=SUM(Orders[Amount])`) and the measure `Share` (`=[Revenue]/CALCULATE([Revenue], ALL(Orders[Region]))`). Excel keeps measures in its data model part, which Sheetwrite does not write, so the export warned "Pivot table Revenue by region was not written as a native pivot because a model pivot needs an Excel data-model binary; its current values were written as cells and it remains in Sheetwrite metadata".

1. Open the file.
2. Write down what D1:G6 show.
3. Open **Data › Relationships** and **Data › Data Model › Manage Data Model** (Power Pivot), if your Excel has it. Write down whether any table or measure is listed.

Expected:

- Excel opens the file without a repair message.
- The table `Orders` and its values are as in the input file.
- D1:G6 hold the pivot's values as plain cells: `Region`, `Sum of Amount`, `Revenue`, `Share`; East 180, 180, 27%; North 190, 190, 29%; South 95, 95, 15%; West 190, 190, 29%; `Total` 655, 655, 100%. The share cells use the `0%` format. Excel shows no PivotTable there, as in check 7.
- No relationship or measure is listed in Excel.

## 13. Measures with no relationships through Excel (#230)

The workbook's data model has the measures `Revenue` and `Share` over the table `Orders`, and no relationships. They are in the Sheetwrite metadata sheet, which Excel keeps hidden.

1. Open the file.
2. Change B2 from 120 to 125.
3. Save as `measures-only-model-excel.xlsx`.

Expected: Excel opens and saves the file without a repair message. After import, Sheetwrite has the measures `Revenue` and `Share` with their formulas and home table `Orders`, and B2 is 125.

## 14. A dashboard in Excel (#231)

Sheet `Dashboard` is a Sheetwrite dashboard: the model pivot `Revenue by region`, a `Region` slicer that keeps East, North and West, a KPI card of `Revenue`, and a PivotChart of `Revenue`. The export wrote it as a worksheet of the items' current values and a native column chart that reads the pivot item's cells, and warned "Dashboard sheets were written as worksheets of their current values and charts; they are interactive only in Sheetwrite".

1. Open the file and select sheet `Dashboard`.
2. Write down A1:D6, F1:F4 and H1:H2.
3. Select the chart. Write down its title, its categories and its bar heights, and whether **Chart Design › Select Data** shows a range or no range.

Expected:

- Excel opens the file without a repair message.
- A1 is `Revenue by region`. A3:D5 list East 180, 180, 27%; North 190, 190, 29%; West 190, 190, 29%. Row 6 is `Total` 560, 560, 85%. The share total is not 100% because `ALL` removes the slicer's region filter too, as in DAX.
- F1 is `Region`, and F2:F4 list East, North and West.
- H1 is `Revenue` and H2 is 560.
- The chart draws three columns, East 180, North 190 and West 190, titled `Revenue by region`. Select Data shows the series `Revenue` with the values `='Dashboard'!$C$3:$C$5` and the axis labels `='Dashboard'!$A$3:$A$5`.

## 15. Multi-level category labels (#501)

Sheet `Sales` holds A1:C5: `Region`, `Segment`, `Amount`; East, Retail, 10; (blank), Online, 7; West, Retail, 4; (blank), Online, 11. Its column chart `Amount by region and segment` reads the categories A2:B5. Its bar chart `One row of labels` reads the same cells with **Format Axis › Labels › Multi-level Category Labels** cleared (`c:noMultiLvlLbl`). Sheet `Orders` holds the table `Orders`, and sheet `Report` holds the PivotTable `Sales by segment` by region, then segment, in compact layout with subtotals, and a PivotChart of it. Its categories are a `c:multiLvlStrRef` over the PivotTable's row labels A3:A9, with the leaf items and regions in its cache. Sheet `Board` is a dashboard with only a chart over a pivot, so no written cells hold the chart's points: its categories are a `c:multiLvlStrRef` with the formula `#REF!` and the labels in its cache.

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


## 16. Fraction and Text formats (#799)

Sheet `Cases` holds the cases of `test/fixtures/number-format-cases.json` whose note starts with "unsure", one per row. Column A is the value, shown with the format code in column B. Column C is `TEXT(A, B)` between brackets, so leading and trailing spaces show. Column D is what Sheetwrite shows, also between brackets. Column E is `TRUE` when C and D are the same. Column F says why the case is unsure.

1. Open the file and let it calculate.
2. Write down every row whose column E is `FALSE`, with its column C.
3. Save as `number-format-unsure-excel.xlsx`.

Expected:

- Column E is `TRUE` in every row.
- Column A shows the same text as column D, without the brackets.
- Where a row differs, Excel's column C replaces the row's text in `number-format-cases.json`, and both formatters change to match it.

## 17. Paste Special's operations on formulas and text (#821)

Sheetwrite's Paste Special follows Excel's Paste options page, which does not say what an operation does with formulas and text. Check these in a new workbook:

1. Type `10` in A1, `=A1*2` in A2, `abc` in A3 and leave A4 blank. Type `1` in C1, `=5` in C2, `7` in C3 and `xyz` in C4.
2. Select A1:A4, **Copy**. Select C1, **Home › Paste › Paste Special…**, choose **Values** and **Add**, **OK**.
3. Undo, then do step 2 again with **All** and **Add**, then with **Divide** and `0` typed in A1.

Expected (what Sheetwrite does): with Values and Add, C1 is `11`, C2 is the formula `=(5)+20`, C3 stays `7` (the copied text leaves it), C4 stays `xyz` (the target's text stays). With All and Add, C2 is `=(5)+(C1*2)`: the copied `=A1*2` shifted two columns, as a copy shifts it. Dividing by a copied `0` gives `#DIV/0!`. Record the cell contents Excel shows, formulas included.

## 18. AutoFill series that Excel's table does not list (#827, #824)

Excel's AutoFill table names `Qtr3`, `1st Period` and `text1, textA`. Sheetwrite generalises them; check these in a new workbook. For each, type the source, select it and drag the fill handle down four rows.

1. `A1` in D1 and `B1` in D2 (one column; select both). Sheetwrite: D3:D6 read `A2`, `B2`, `A3`, `B3`.
2. `Quarter 4` in F1. Sheetwrite: `Quarter 1`, `Quarter 2`, `Quarter 3`, `Quarter 4`.
3. `1 Apple` in G1. Sheetwrite copies it (only an ordinal such as `1st` counts at the start).
4. `Q4 2024` in H1. Sheetwrite: `Q4 2025`, `Q4 2026`… (the number at the end counts).
5. 2026-01-03 (a Saturday) in I1, drag down five rows, **Auto Fill Options › Fill Weekdays**. Sheetwrite: 2026-01-05 to 2026-01-09, Monday to Friday.

Record what Excel fills in each case.

## 19. Data validation that a fill copies (#926)

Excel's pages say a fill copies cells with their formats; they do not say which Auto Fill Options choice keeps a cell's validation. Check in a new workbook:

1. Type `Apple` in A1 and give A1 a list rule (`Apple,Pear`) with **Data › Data Validation**. Give A2 a list rule (`X,Y`).
2. Drag A1's fill handle down to A3. Sheetwrite: A1:A3 have the `Apple,Pear` rule, and A2 holds `Apple` although its old rule refused it.
3. Open **Auto Fill Options › Fill Without Formatting**. Sheetwrite: A2 has its `X,Y` rule again, with `Apple` in it.
4. Open **Auto Fill Options › Fill Formatting Only**. Sheetwrite: A2:A3 have the `Apple,Pear` rule and their old values.
5. Type `5` in C1 and give C1 a Custom rule `=C1>D1`. Drag C1's fill handle down to C3, then open C3's rule. Sheetwrite: it reads `=C3>D3`.

Record the rule over each cell after each step.

## 20. Categories and series of an inserted chart (#1420)

When Excel inserts a chart from a selection, it splits the selection into categories, series names and values, and [puts the longer side of the data on the horizontal axis](https://support.microsoft.com/en-us/excel/change-how-rows-and-columns-of-data-are-plotted-in-a-chart). Sheetwrite splits it this way:

- A blank top-left cell makes the first row and the first column labels.
- Otherwise the leading columns whose cells under the first row are text or dates are the categories, one level each, and the first row names the series when its cells are text or dates. Numbers under a text header, such as years, are a series.
- With more rows than columns of values each column is a series; otherwise each row is.
- Ranges selected together with Ctrl are one table when they have the same rows (their columns in selection order) or the same columns (their rows in that order).

On sheet `20 Chart from range` of `excel-checks-0.7.0.xlsx`, select each range, then **Insert › Charts › Column › Clustered Column**:

1. A9:C20 (Date, Units, Revenue, with dates in A10:A20). Sheetwrite: the series Units and Revenue, named by B9 and C9, over the categories A10:A20.
2. E9:H13 (Region, Store, Units, Revenue). Sheetwrite: the series Units and Revenue over two levels of categories, E10:F13.
3. J9:L13 (Year, Units, Revenue, with years as numbers). Sheetwrite: three series, Year, Units and Revenue, and no category range.
4. N9:O13 (N9 blank, years under it, Units beside them). Sheetwrite: the series Units over the categories N10:N13.
5. Q9:U11 (Region, Q1 to Q4; North and South). Sheetwrite: the series North and South, one per row, named by Q10 and Q11, over the categories R9:U9.
6. W9:W20, then hold Ctrl and select Y9:Y20 and AA9:AA20 (Date, Units and Revenue of W9:AA20, without Store and Cost). Sheetwrite: the series Units and Revenue, named by Y9 and AA9, over the categories W10:W20.

Save as `excel-checks-0.7.0-excel.xlsx`. `bun scripts/excel-checks-read.ts` compares each chart's series names, categories and values with the ones Sheetwrite inserts. Where a chart differs, record what **Chart Design › Select Data** shows for it.

## 21. The number format of the status bar's Average and Sum (#1438)

Microsoft's pages do not say which number format the status bar uses. Excel users report that it is the active cell's ([Microsoft Tech Community](https://techcommunity.microsoft.com/discussions/excelgeneral/excel-status-bar-sum-bug/3754855)), and that when every selected cell has one format the status bar uses it ([Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5176712/set-display-format-of-sum-of-selected-cells-excel)). Sheetwrite uses the active cell's format, General when it has none, and counts dates as numbers. Check in a new workbook:

1. Type `Revenue` in A1, `1234.5` in A2 and `99.25` in A3, and format A2:A3 as Currency. Select A1:A3 from A1. Sheetwrite: `Average: 666.875` and `Sum: 1333.75`.
2. Select A3:A1 from A3. Sheetwrite: `Average: $666.88` and `Sum: $1,333.75`.
3. Type `1/2/2026` in C1 and `10` in D1. Select C1:D1 from C1. Sheetwrite: `Average: 1/6/1963` and `Sum: 1/12/2026`. Select D1:C1 from D1. Sheetwrite: `Average: 23017` and `Sum: 46034`.

Record Average and Sum after each step.

## 22. The status bar with an error value in the selection (#1438)

Microsoft's pages do not say what the status bar shows when a selected cell holds an error value. Excel users report that Sum and Average go and only the counts stay ([Professor Excel](https://professor-excel.com/status-bar-shows-wrong-result/), reason 3). Sheetwrite shows only Count then. Check in a new workbook, with Count, Numerical Count, Average, Sum, Minimum and Maximum turned on in the status bar's menu:

1. Type `4` in A1, `=1/0` in A2 and `8` in A3, and select A1:A3. Sheetwrite: `Count: 3`, and no Average or Sum.
2. Type `#N/A` in A2 and select A1:A3 again. Sheetwrite treats a typed `#N/A` as text: `Average: 6`, `Count: 3` and `Sum: 12`.
3. Type `=NA()` in A2 and select A1:A3 again. Sheetwrite: `Count: 3`, and no Average or Sum.

Record every total the status bar shows after each step.

## 23. Cached formula values and circular references

Excel writes each formula's last result in the file as the cell's cached value, which Protected View, file previews and readers that don't calculate show ([Protected View](https://support.microsoft.com/en-us/office/what-is-protected-view-d6f09ac7-e6b9-4495-8e43-2bbcdbcb6653)). Sheetwrite's export now writes them too. Microsoft's pages say a circular reference shows 0 or the last calculated value ([circular references](https://support.microsoft.com/en-us/office/remove-or-allow-a-circular-reference-8540bd0f-6e97-4483-bcf7-1b49cd50d123)), but not what Excel saves for it. Sheetwrite shows `#CYCLE!` and saves 0, with no error.

1. Download `excel-checks-0.7.0.xlsx` from the release tracker and open it, so Excel opens it in Protected View. Sheetwrite: before **Enable Editing**, every formula cell shows the value it showed in Sheetwrite, not a blank.
2. In a new workbook, type `=A1+1` in A1 and close the circular-reference warning. Type `=1/0` in B1 and `=1=1` in C1. Save as `cached-values-excel.xlsx`.
3. Rename a copy to `.zip` and open `xl/worksheets/sheet1.xml`. Sheetwrite writes `<c r="A1"><f>A1+1</f><v>0</v></c>`, `<c r="B1" t="e"><f>1/0</f><v>#DIV/0!</v></c>` and `<c r="C1" t="b"><f>1=1</f><v>1</v></c>`.

Record what step 1 shows and the three cells Excel wrote in step 3.

## 24. The default PivotTable style (#1462)

Sheetwrite draws every pivot in `PivotStyleLight16` and takes it to be Excel's default for a new PivotTable ([Design the layout and format of a PivotTable](https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80)). Its fills are Accent 1 Lighter 80 % (`#dae3f3` on white), its lines Accent 1 Lighter 40 % (`#8faadc`), and each compact row field is indented one level. Check in a new workbook:

1. Type `Date`, `Region`, `Units` in A1:C1 and the rows `2025-01-01, East, 1`, `2025-01-01, West, 2` and `2025-02-01, East, 3` under them. Insert a PivotTable of A1:C4 at E1 with Date and Region in Rows and Sum of Units in Values.
2. On PivotTable Design, hover the highlighted style in the gallery. Sheetwrite: `Light Blue, Pivot Style Light 16`, with Row Headers and Column Headers checked and both Banded options clear.
3. Write down the fill and border colours of the header row and the Grand Total row, which rows are bold, and the indent of the Region labels (Format Cells › Alignment › Indent). Sheetwrite: header row and Grand Total row filled `#dae3f3`, a `#8faadc` line under the header row and over the Grand Total row; the date rows and Grand Total bold; the Region labels one level in.

Record what Excel shows after each step.

## 25. Coercion the function pages don't state

Microsoft's pages for VALUE, TEXT, WEEKNUM, LARGE, PERCENTILE.INC, LOOKUP, MATCH, N, T, SEQUENCE and HYPERLINK don't say what these formulas give, and the compatibility checks of `scripts/conformance/generate.ts` assume Sheetwrite's answers. G9 is empty, H9 holds the text `2`, and I9:I10 hold 1 and 2.

| Formula | Sheetwrite | Why |
|---|---|---|
| `=VALUE(G9)` | `0` | An empty cell is 0 to a function that reads a number; `=VALUE("")` is `#VALUE!`. |
| `=TEXT(G9,"0.00")` | `0.00` | The same rule; with a date code TEXT shows day 0 of 1900. |
| `=WEEKNUM(G9)` and `=WEEKNUM(0)` | `0` | Serial 0 is 1900-01-00, the Saturday before Sunday, January 1, 1900, so it falls before week 1. |
| `=WEEKNUM(0,2)` | `1` | With weeks from Monday, that Saturday is in the week of January 1. |
| `=LARGE(H9,1)` and `=PERCENTILE.INC(H9,0.5)` | `#NUM!` | Text in a reference is skipped, as it is in a range, so the array is empty. |
| `=LOOKUP(H9,{-100;60;60},{1;2;3})` | `#N/A` | The approximate search of LOOKUP, MATCH and VLOOKUP halves over the values of the key's type only, so the text `2` finds no number ([Microsoft Q&A on how the search halves](https://learn.microsoft.com/en-us/answers/questions/5222559/how-some-function-like-lookup-vlookup-match-perfor)). |
| `=LOOKUP(2,1/({1;0;1}=1),{"a";"b";"c"})` | `c` | The halving skips the error values, so the last 1 is found. |
| `=MATCH(1,{1,1,1},1)` | `3` | Among equal values the halving answers the last one. |
| `=N(I9:I10)` and `=T(I9:I10)` | `1` and empty text | N and T read the top-left cell of a range, as `=SUM(N(A1:A3))` does in Excel. |
| `=SUM(SEQUENCE(I9:I10,2))` | `2` | SEQUENCE runs once for each cell, and each element keeps only the top-left value of its own sequence, as Excel gives 1 for `=SEQUENCE(5,,{1})`. |
| `=ROWS(HYPERLINK(I9:I10,"Docs"))` | `2` | HYPERLINK runs once for each cell. |

1. Open sheet `25 Coercion` of `excel-checks-0.7.0.xlsx`: Excel fills the "Excel shows" column when the file opens.
2. In a new workbook, type each of `=PI(1)`, `=TRUE(1)`, `=NA(1)`, `=AND()`, `=COUNTIF(1/0,">1")` and `=ROW(1)` in a cell and press Enter. Sheetwrite's formula bar refuses each with "There's a problem with this formula", and a file that holds one shows `#VALUE!`; Excel is expected to refuse each one too, with "You've entered too many arguments for this function" (or too few, for `=AND()`) or "There's a problem with this formula".

Record any row whose "Same?" is FALSE, and what Excel did in step 2.

## 26. Excel slicers and timelines after a Sheetwrite save (#1480)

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

## 27. A query table after a Sheetwrite save (#1480)

Microsoft's pages say a query table refreshes from its connection ([Refresh an external data connection](https://support.microsoft.com/en-us/office/refresh-an-external-data-connection-in-excel-1524175f-777a-48fc-8fc7-c8514b984440)). Sheetwrite keeps the query table's part and the connections and writes the table as a query table again ([Query tables](/docs/import-export/kept-parts-and-round-trips/#query-tables)); without a Power Query codec, it also keeps the query's M unchanged.

1. Save `test/fixtures/excel-checks/people.csv` from the `develop` branch on your computer. In a new workbook, select **Data › From Text/CSV**, choose it and select **Load**.
2. Save as `query-table-excel.xlsx` and close it.
3. Run the command of check 26, step 6, with `query-table-excel.xlsx query-table-sheetwrite.xlsx`.
4. Open `query-table-sheetwrite.xlsx` in Excel. Change a value in `people.csv`, save it, and select **Data › Refresh All**.

Expected (Sheetwrite's answer):

- Excel opens the file without a repair message.
- **Data › Queries & Connections** lists `people`, and selecting a cell of the table shows the **Query** tab.
- In step 4, the table shows the changed value.

Record what differs, and attach `query-table-excel.xlsx`.

## 28. Implicit intersection (`@`)

Microsoft documents where Excel shows `@` in a formula without dynamic-array metadata for ranges, INDEX, OFFSET and user-defined functions ([implicit intersection operator](https://support.microsoft.com/en-us/office/implicit-intersection-operator-ce3be07b-0101-4450-a24e-c1c999be2b34)), and lists the functions that can return ranges or arrays ([Excel functions that return ranges or arrays](https://support.microsoft.com/en-us/office/excel-functions-that-return-ranges-or-arrays-7d1970e2-cbaa-4279-b59c-b9dd3900fc69)). It does not say what Excel shows for an array constant or for ROW of a range in such a formula, or what it writes for `@` before a defined name of several cells. Sheetwrite reads a legacy formula as described in [implicit intersection in XLSX files](/docs/features/formulas/operators/#implicit-intersection-in-xlsx-files).

1. In a Sheetwrite grid, type `1` to `5` in A1:A5 and define the name `Prices` for A1:A5.
2. Type these formulas in column B and export the workbook as XLSX. Sheetwrite writes each one as the third column says.

   | Cell | Formula | Written as | Sheetwrite shows |
   |---|---|---|---|
   | B2 | `=@A1:A5` | `<f>A1:A5</f>` | `2` |
   | B3 | `=@Prices` | `<f>_xlfn.SINGLE(Prices)</f>` | `3` |
   | B4 | `=@{10,20,30}` | `<f>{10,20,30}</f>` | `10` |
   | B5 | `=@ROW(C1:C3)` | `<f>ROW(C1:C3)</f>` | `1` |
   | B6 | `=SUM(A1:A3*A3:A5)` | a dynamic array, `cm="1"` | `26` |

3. Open the file in Excel. Expected: B2 to B5 show the formulas with `@` as Sheetwrite does, and B6 shows `=SUM(A1:A3*A3:A5)` without `@` or braces, with the same values. Record each formula and value that differs.
4. In Excel, type `=@Prices` in B8 and save as `implicit-intersection-excel.xlsx`. Record the `<f>` of B8 in `xl/worksheets/sheet1.xml`.
5. Import the saved file in Sheetwrite. Expected: B2 to B6 come back as Excel showed them. If Excel wrote B8 as `<f>Prices</f>`, Sheetwrite reads it as `=Prices`, which spills: the formula text does not tell that `Prices` refers to several cells. Record what Sheetwrite shows for B8.
