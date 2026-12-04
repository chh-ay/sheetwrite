---
id: external-links
alias: 10
issue: "#226"
input: "`test/fixtures/excel-checks/links-sheetwrite-export.xlsx` and `Budget.xlsx`"
result: "`links-excel.xlsx`"
---

# External links from a Sheetwrite workbook (#226)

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
