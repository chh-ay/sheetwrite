---
id: table-autofilter
issue: "#1470"
input: "none; type the values into a new workbook"
result: "table-autofilter-excel.xlsx"
---

# A table's own AutoFilter (#1470)

Microsoft's page [Filter data in a range or table](https://support.microsoft.com/en-us/office/filter-data-in-a-range-or-table-01832226-31b5-4568-8806-38c37dcc180e) says a table gets filter buttons on its header, and that Data › Filter in a table removes its filters and shows every row. These steps check what the page leaves open.

In a new workbook, type into A1:B6: `Item`, `Qty`; apple, 3; Apricot, 12; banana, 7; fig, 20; grape, 12. Type the same values into D1:E6.

1. Select A1, press Ctrl+T and choose OK. Open the Qty button and choose Number Filters › Greater Than… with 10. Write down the rows that hide, whether the row numbers of the table's rows turn blue, and what the status bar says.
2. With a cell of the table selected, clear **Table Design › Filter Button**. Write down whether the rows show again. Check Filter Button again and write down whether the Qty filter comes back.
3. Filter Qty to Greater Than 10 again. Select **Table Design › Header Row** to clear it, then check it again. Write down whether the filter came back.
4. Select D1 and choose **Data › Filter**, then filter E to Greater Than 10. Select D1:E6 and press Ctrl+T, then OK. Write down whether the worksheet's filter buttons go, whether the hidden rows show, and whether the new table has its own buttons.
5. Undo step 4's table. Select A1:E6 and choose **Data › Filter**. Write down what Excel does and any message it shows.
6. Clear Table1's Header Row, select A3 and choose **Data › Filter**. Write down what Excel does.
7. Save as `table-autofilter-excel.xlsx`.

Expected, as Excel 16.0.20625 does it and Sheetwrite does too:

- Step 1: rows 2 and 4 (apple and banana) hide; Apricot, fig and grape show. The row numbers of the table's rows are blue. The status bar says `3 of 5 records found`.
- Step 2: off hides the buttons and keeps the filter, so rows 2 and 4 stay hidden; on again shows the buttons with the Qty filter still applied.
- Step 3: the filter is gone after the header row comes back.
- Step 4: the worksheet's AutoFilter becomes the table's own filter and stays, so rows 2 and 4 stay hidden; the table has its own buttons.
- Step 5: Data › Filter does nothing and shows no message, as Sheetwrite's does over a table and other cells.
- Step 6: Data › Filter turns the table's header row back on and shows its filter buttons.
