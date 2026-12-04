---
id: showcase-download-queries
issue: "none"
input: "**Download .xlsx** on the Queries showcase"
result: "none; record what Excel shows"
---

# The Queries showcase download

The [Queries showcase](https://www.sheetwrite.dev/showcases/queries/) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

The page's queries read sources the host page supplies, not a file or URL, so their M starts with `error Error.Record("Sheetwrite.HostSource", …)`. The export warns that each query's source locator and conversion culture differ in Excel.

1. On the Queries showcase, press **Download .xlsx**.
2. Open `sheetwrite-queries.xlsx`. If Excel shows a security bar, select **Enable Content**.
3. Open **Data › Queries & Connections**. Write down the queries it lists. Right-click `Region totals` and select **Edit**. Write down the applied steps and close the Power Query editor without changes.
4. Write down the tables `RegionTotals` on sheet `Report` and `LargeOrders` on sheet `Large orders`, and E1:F3 of `Report`.
5. Select **Data › Refresh All**. Write down the error Excel shows.

Expected:

- Excel opens the file without a repair message.
- Queries & Connections lists `Regions`, `Region totals` and `Large orders`. `Region totals` opens in the Power Query editor with the steps Source, Typed and Step 1 to Step 4.
- The tables hold the values the page showed when you downloaded, and E1:F3 read them.
- Refresh All stops with the error `The host application supplies this source.` for each query and leaves the tables as they are.
