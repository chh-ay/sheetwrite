---
"@sheetwrite/xlsx": minor
---

Reading back a workbook Sheetwrite wrote before 0.8.0 no longer clears the defaults that writer put in its charts: a legend it wrote on the right reads as `legend: "right"` and a line series it wrote without a marker reads with an automatic marker (`marker: {}`). Workbooks written by 0.8.0 read back as before. Set `legend` or `marker` yourself if you want the chart's defaults back.
