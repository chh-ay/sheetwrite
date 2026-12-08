---
"@sheetwrite/charts": patch
"@sheetwrite/xlsx": patch
---

Charts made in Excel show their automatic titles. Excel saves a chart title or an axis title nobody typed without text and draws "Chart Title", the series name on a pie or a chart with one series, or "Axis Title"; XLSX import used to drop those titles. A chart with one series that Excel left without a title element but with `c:autoTitleDeleted val="0"` shows its series name, as in Excel. The chart title draws at Excel's 14 pt, regular weight.
