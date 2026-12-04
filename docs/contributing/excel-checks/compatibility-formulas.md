---
id: compatibility-formulas
issue: "none"
input: "`excel-formula-checks.xlsx`, from `bun run compatibility:excel:workbook`"
result: "`excel-formula-checks-excel.xlsx`"
---

# The compatibility formula checks in Excel

The expected values of the compatibility checks, which the Evidence vault on the interoperability showcase counts, come from Sheetwrite's own check generator (`scripts/conformance/generate.ts`), not from Excel. A pass shows that Sheetwrite agrees with the generator's reading of the cited source. This workbook records what Excel answers for the same formulas.

`bun run compatibility:excel:workbook` writes `excel-formula-checks.xlsx` through Sheetwrite's XLSX export. Each formula check that applies has its own sheet, `Case0001` on, with its inputs and its formula in the cells the check names, so a formula such as `ROW(A2)=2` reads the same cells as in Sheetwrite's run. The first sheet, `Checks`, lists each check: its ID, its sheet, its inputs, its formula as text, the expectation the generator wrote, an "Excel result" formula that reads the check's cell, and the check's SHA-256. The file holds no results, and it asks Excel to calculate the whole workbook when it opens. It leaves out the checks that call `SHEET`, because they expect their sheet to be the first one, and the command lists them.

1. Close every other workbook. All open workbooks use the calculation settings of the first one Excel opens ([How Excel determines the current mode of calculation](https://learn.microsoft.com/en-us/troubleshoot/microsoft-365-apps/excel/current-mode-of-calculation)), and four checks need this workbook's iterative calculation.
2. Open `excel-formula-checks.xlsx` in Microsoft 365 Excel for Windows or Mac, en-US locale. If it opens in Protected View, select **Enable Editing**, so that Excel calculates it.
3. Wait until the status bar no longer shows **Calculating**. Every row of the "Excel result" column then shows a value.
4. Save it as `excel-formula-checks-excel.xlsx`, in the Excel Workbook format, and attach it to the release tracker.

`bun run compatibility:excel:read excel-formula-checks-excel.xlsx` reads the result Excel saved in each check's cell. It refuses a file that Excel did not save, or saved before calculating. It takes the save time from the file's document properties, or else from its newest ZIP entry time, which has no time zone, and says so. It finds each check by the ID and the check SHA-256 on the `Checks` sheet, a hash of what Excel ran (the formula, its cells and the calculation), so a file written for an older test set still records the checks that did not change, and it lists the others. It prints each check whose Excel result differs from Sheetwrite's result or from the generated expectation, with the three values. Excel's text for the date check comes from `TEXT` with the check's number format, because a file holds no displayed text.

The command writes Excel's results to `scripts/conformance/captures/<SHA-256>.json`, named by the hash of its bytes. Review the printed differences, then commit the capture: committing it is the review. From then on every check it covers carries Excel's result in the published compatibility results, as long as the check's SHA-256 still matches. The Evidence vault counts the checks recorded from Excel and lists each one where Excel differs from the expected value, and `bun run compatibility:check` reports the differences as a blocked release check instead of failing the local checks.
