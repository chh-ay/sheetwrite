---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

**An array formula or a pivot table that runs past a sheet's last row or column calculates whole, as in Excel.** Until now it showed `#SPILL!` there. It still does past row 1,048,576 or column XFD, or where a cell is in the way.

- Formulas that read the array and XLSX export get all of its values. A grid whose sheet has fewer rows than the array shows the part that fits.
- Adding rows or columns at the end of a sheet no longer calculates every formula of the workbook. With 100,000 formulas it takes a fraction of a millisecond in place of 6 ms.
- All array formulas and pivot tables of a workbook together can fill 8,388,608 cells, eight full columns, instead of two. Past that, a formula still shows `#NUM!`.
