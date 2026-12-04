---
"@sheetwrite/xlsx": patch
---

An Excel error cell, such as a cached `#N/A`, imports as an error value, as Excel reads it, when it holds one of the seven error constants: formulas see an error, and the import no longer warns. Any other error code still imports as text, with its warning. A typed error value exports as an Excel error cell, and table import and export carry its code as text.
