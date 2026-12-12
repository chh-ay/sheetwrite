---
"@sheetwrite/core": patch
---

An Excel file with a large part that the workbook keeps as it is, such as a data model of a few hundred thousand rows, imports again. The snapshot check of a kept part's base64 failed once the part passed about 7.5 MB: in Bun the workbook was rejected as invalid, and in Node the check threw "Maximum call stack size exceeded". It now checks each character in one pass and accepts exactly what it accepted before.
