---
id: external-link-added
alias: 11
issue: "#226"
input: "`test/fixtures/excel-checks/links-sheetwrite-export.xlsx`"
result: "none; record what Excel shows"
---

# A link Sheetwrite added for a book a formula names (#226)

B4 of the same file is `=[Prices.xlsx]List!B2`. The workbook had no link for `Prices.xlsx`, so Sheetwrite's export added one without values, as Excel does when a formula names a closed workbook.

1. Open `links-sheetwrite-export.xlsx` from a folder that holds no `Prices.xlsx`. Do not enable content.
2. Write down B4 and its formula in the formula bar.
3. Select **Data › Queries & Connections › Edit Links**, select `Prices.xlsx` and **Check Status**. Write down the status.

Expected: the formula still names `Prices.xlsx` and sheet `List`; Excel may show the folder path in front of the book name. B4 shows `#REF!`, as in Sheetwrite, because the link has no saved values. Edit Links lists `Prices.xlsx`, and Check Status reports that the source is not found.
