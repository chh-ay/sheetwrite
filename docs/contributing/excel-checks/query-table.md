---
id: query-table
alias: 27
issue: "#1480"
input: "none; build it in Excel as the steps say"
result: "`query-table-excel.xlsx`, then record what Excel shows for `query-table-sheetwrite.xlsx`"
---

# A query table after a Sheetwrite save (#1480)

Microsoft's pages say a query table refreshes from its connection ([Refresh an external data connection](https://support.microsoft.com/en-us/office/refresh-an-external-data-connection-in-excel-1524175f-777a-48fc-8fc7-c8514b984440)). Sheetwrite keeps the query table's part and the connections and writes the table as a query table again ([Query tables](/docs/import-export/kept-parts-and-round-trips/#query-tables)); without a Power Query codec, it also keeps the query's M unchanged.

1. Save `test/fixtures/excel-checks/people.csv` from the `develop` branch on your computer. In a new workbook, select **Data › From Text/CSV**, choose it and select **Load**.
2. Save as `query-table-excel.xlsx` and close it.
3. Run the command of [`slicers-timelines`](slicers-timelines.md), step 6, with `query-table-excel.xlsx query-table-sheetwrite.xlsx`.
4. Open `query-table-sheetwrite.xlsx` in Excel. Change a value in `people.csv`, save it, and select **Data › Refresh All**.

Expected (Sheetwrite's answer):

- Excel opens the file without a repair message.
- **Data › Queries & Connections** lists `people`, and selecting a cell of the table shows the **Query** tab.
- In step 4, the table shows the changed value.

Record what differs, and attach `query-table-excel.xlsx`.
