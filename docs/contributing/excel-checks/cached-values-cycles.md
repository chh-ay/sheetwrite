---
id: cached-values-cycles
alias: 23
issue: "none"
input: "`excel-checks-0.8.0.xlsx`, then a new workbook"
result: "`cached-values-excel.xlsx`"
---

# Cached formula values and circular references

Excel writes each formula's last result in the file as the cell's cached value, which Protected View, file previews and readers that don't calculate show ([Protected View](https://support.microsoft.com/en-us/office/what-is-protected-view-d6f09ac7-e6b9-4495-8e43-2bbcdbcb6653)). Sheetwrite's export now writes them too. Microsoft's pages say a circular reference shows 0 or the last calculated value ([circular references](https://support.microsoft.com/en-us/office/remove-or-allow-a-circular-reference-8540bd0f-6e97-4483-bcf7-1b49cd50d123)), but not what Excel saves for it. Sheetwrite shows `#CYCLE!` and saves 0, with no error.

1. Download `excel-checks-0.8.0.xlsx` from the release tracker and open it, so Excel opens it in Protected View. Sheetwrite: before **Enable Editing**, every formula cell shows the value it showed in Sheetwrite, not a blank.
2. In a new workbook, type `=A1+1` in A1 and close the circular-reference warning. Type `=1/0` in B1 and `=1=1` in C1. Save as `cached-values-excel.xlsx`.
3. Rename a copy to `.zip` and open `xl/worksheets/sheet1.xml`. Excel 16.0.20625 writes `<c r="A1"><f ca="1">A1+1</f><v>0</v></c>`, `<c r="B1" t="e"><f>1/0</f><v>#DIV/0!</v></c>` and `<c r="C1" t="b"><f>1=1</f><v>1</v></c>`, and Sheetwrite writes the same: `ca="1"` marks the circular formula, which Excel calculates on every recalculation.

Record what step 1 shows and the three cells Excel wrote in step 3.
