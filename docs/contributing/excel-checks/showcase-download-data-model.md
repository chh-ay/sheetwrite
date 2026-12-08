---
id: showcase-download-data-model
issue: "none"
input: "**Download .xlsx** on the Data model showcase"
result: "none; record what Excel shows"
---

# The Data model showcase download

The [Data model showcase](https://www.sheetwrite.dev/showcases/data-model/) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

1. On the Data model showcase, press **Download .xlsx**. The export warns that the pivot `Revenue by group` was written as cells.
2. Open `sheetwrite-data-model.xlsx`.
3. Write down the pivot's cells on sheet `Report`, and the tables on sheets `Orders` and `Lookups`.
4. Open **Data › Relationships** and, if your Excel has it, **Data › Data Model › Manage Data Model**.

Expected:

- Excel opens the file without a repair message.
- `Report` holds the pivot's values, with the measure `Average order`, as plain cells: Excel shows no PivotTable there. `GETPIVOTDATA` in column H shows `#REF!`, because no PivotTable is there.
- `Orders` holds the table `Orders`, and `Lookups` the tables `Products` and `Regions`.
- Excel lists the relationships `Orders[Product] → Products[Product ID]` and `Orders[Region] → Regions[Code]`, the model tables `Orders`, `Products` and `Regions`, and the measure `Average order`, whose formula is `SUM(Orders[Amount])/COUNT(Orders[Amount])`.
