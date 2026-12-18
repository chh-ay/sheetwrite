---
"@sheetwrite/xlsx": patch
---

Opening and saving workbooks without charts starts faster: the XLSX codec loads its chart reading and writing code only for a workbook that has charts, so the codec's first download is about 9 KB (Brotli) smaller. Workbooks with charts open and save as before.
