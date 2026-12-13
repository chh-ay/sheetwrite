---
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Measures can use DAX time intelligence over a table of dates: `TOTALYTD`, `TOTALQTD` and `TOTALMTD` (with a fiscal year end such as `"6/30"`), `DATESYTD`, `DATESQTD`, `DATESMTD`, `SAMEPERIODLASTYEAR`, `DATEADD`, and the `PREVIOUS` and `NEXT` month, quarter and year functions, so `=CALCULATE([Sales], SAMEPERIODLASTYEAR(Dates[Date]))` is last year's sales. Values by month, year and in total were checked against Excel's own data model, and XLSX export writes these measures into Excel's model, where Excel computes the same values.
