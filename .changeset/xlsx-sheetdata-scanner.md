---
"@sheetwrite/xlsx": patch
---

XLSX import reads worksheet rows straight from the worksheet text, without building an element for each row and cell. The bench corpus imports about 13% faster and a 50,000-row file about 18% faster; resource limits, error messages and the imported snapshot are unchanged.
