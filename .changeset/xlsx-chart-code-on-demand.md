---
"@sheetwrite/xlsx": patch
---

Opening or saving a workbook without charts no longer downloads the XLSX codec's chart code, which is about 9 KB less (Brotli). A workbook with charts loads that code when it needs it.
