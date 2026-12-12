---
id: showcase-download-data-model
issue: "none"
input: "**Download .xlsx** on the Data model showcase"
result: "none; record what Excel shows"
---

# The Data model showcase download

The [Data model showcase](https://www.sheetwrite.dev/showcases/analysis/#data-model) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

1. On the Data model showcase, press **Download .xlsx**. The export reports no warning.
2. Open `sheetwrite-data-model.xlsx`.
3. Write down the pivot's cells on sheet `Report`, and the tables on sheets `Orders` and `Lookups`.
4. Open **Data › Relationships** and, if your Excel has it, **Data › Data Model › Manage Data Model**.

Expected:

- Excel opens the file without a repair message.
- `Report` holds the PivotTable `Revenue by group` over the data model, with `Revenue`, `Orders` and the measure `Average order`; **PivotTable Analyze › Refresh** keeps its values. `GETPIVOTDATA` in column H reads `"[Measures].[Sum of Amount]"` and `"[Measures].[Count of Order]"`, Excel's names for the values, and shows `259400` and `240` when the file opens and after a refresh.
- `Orders` holds the table `Orders`, and `Lookups` the tables `Products` and `Regions`.
- Excel lists the relationships `Orders[Product] → Products[Product ID]` and `Orders[Region] → Regions[Code]`, the model tables `Orders`, `Products` and `Regions`, and the measure `Average order`, whose formula is `DIVIDE(SUM(Orders[Amount]), COUNTROWS(Orders))`.
