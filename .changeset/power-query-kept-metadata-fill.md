---
"@sheetwrite/xlsx": patch
---

A workbook an earlier Sheetwrite saved with a query loaded to a table now opens in Excel without a repair after Sheetwrite saves it again. Its kept Power Query part said nothing about the table the query fills; the export now adds those fill details to that part's metadata, the same ones it writes for a new query, and keeps the rest of the part as it was.
