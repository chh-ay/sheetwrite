---
id: query-refresh
alias: 8
issue: "#227"
input: "`test/fixtures/excel-checks/power-query-csv.xlsx`"
result: "`power-query-csv-excel.xlsx`"
---

# A saved query refreshes in Excel (#227)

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
