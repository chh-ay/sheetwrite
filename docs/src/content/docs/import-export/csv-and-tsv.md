---
title: CSV and TSV
headTitle: CSV and TSV import and export
description: Import and export plain table values as CSV or TSV, without installing the optional XLSX package.
---

CSV and TSV need only `@sheetwrite/core`. To read a CSV file into columns, call `fromCsv` with the
columns you expect:

```ts compile title="Read a CSV table"
import { fromCsv } from "@sheetwrite/core";

const data = fromCsv("Customer,Total\r\nAda,120\r\nLin,75\r\n", [
  { key: "customer", header: "Customer", width: 140, type: "text" },
  { key: "total", header: "Total", width: 100, type: "number" },
]);
console.log(data.rowCount); // 2
```

<div class="sw-grid-result" data-caption="CSV data: the first line is the header row, not data">

| Ada | 120 |
| --- | --- |
| Lin | 75 |

</div>

[Try it live: CSV / TSV lab](/showcases/interoperability/#delimited).

<details>
<summary>Full setup</summary>

```ts compile title="Export a table to CSV and a range to TSV"
import {
  downloadBytes, initSheetwrite, SheetwriteStore, toCsv, toTsv,
  type Workbook,
} from "@sheetwrite/core";

await initSheetwrite();
const workbook: Workbook = {
  activeSheet: "s",
  sheets: [{ id: "s", name: "Sales", rowCount: 2, columns: [
    { key: "customer", header: "Customer", width: 140, type: "text" },
    { key: "total", header: "Total", width: 100, type: "number" },
  ] }],
};
// `using` frees the store's WASM memory at the end of the scope, also when a line throws.
using store = new SheetwriteStore(workbook, {
  rowCount: 2, columns: { customer: ["Ada", "Lin"], total: new Float64Array([120, 75]) },
});
const sheet = workbook.sheets[0];
if (!sheet) throw new Error("Missing Sales sheet");
const csv = toCsv(sheet, store);
const tsv = toTsv({ sheet: "s", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } }, store);
downloadBytes(csv, "sales.csv", "text/csv");
console.log(JSON.stringify(tsv)); // "Ada\t120\r\nLin\t75"
```

</details>

## Functions

| Function | Result |
| --- | --- |
| `fromCsv(text, columns, options?)` | `ColumnarData` with every row in memory. The first line is the header row; its fields map to your columns by position. |
| `toCsv(sheet, store, options?)` | A CSV string of the visible columns, with a UTF-8 BOM and CRLF line endings. |
| `toTsv(range, store, options?)` | A TSV string of a range, in the form Excel and Google Sheets paste. |
| `grid.exportCsv(filename)` | Downloads the active sheet at once. |
| `downloadBytes(bytes, filename, mime)` | Downloads a `Uint8Array` or string. |
| `toCsvStream` / `toTsvStream` | [Streams the file](/docs/import-export/large-files-and-streaming/) in chunks, with size limits, and stops when you cancel. |

`fromCsv` fills your visible columns from the CSV fields in order. Hidden columns start as `null`. Extra fields are ignored, and missing fields become `null`. The whole table is read into memory.

## Output and injection safety

`toCsv` writes the rows the user sees, in the order they see them: after sorting the view, filters, hidden rows and collapsed groups. `toTsv` writes the rows as stored instead, so a sorted or filtered view does not change which cells the range covers, and a range given corner to corner in either direction works. TSV uses CRLF with no BOM, and is protected against injection the same way as CSV. Both read the store at most `maxWriterWindowRows` rows at a time, but still return one string in memory.

CSV output is UTF-8 with a BOM and CRLF endings. A text value that starts with `=`, `+`, `-`, `@`, a tab or a CR gets a single quote in front, so a spreadsheet app cannot run it as a formula when the file is opened (CSV injection). For example, the text `=1+1` exports as `'=1+1`, while a cell with a real formula exports the formula's value.

For the full setup, the CSV string is `\uFEFFCustomer,Total\r\nAda,120\r\nLin,75` (BOM and line endings shown as escapes).

Copied formulas and references paste as formulas only within the same Sheetwrite grid. A paste from another grid or app, including spreadsheet HTML, brings no formulas: text that looks like a formula stays text, and everything else is read as if typed. Cells in Excel's Text format stay text, as in Excel. `pasteValues` pastes the values only.

## Options and edge cases

The CSV and TSV functions take `DelimitedTextOptions` for size limits and cancelling. See the [`DelimitedTextOptions` reference](/docs/api/core/delimited-text-options/) and the [hostile-input lab](/showcases/interoperability/#security). These plain-text formats keep no styles, formulas, names or extra sheets.

`signal` is checked before reading starts, then every 1,024 records and every batch of rows read from the store, never for each field. Once it fires, reading and the non-streaming export throw `signal.reason`, and streams fail with it, so a cancel is never a `SheetwriteError`. See [Abort](/docs/import-export/large-files-and-streaming/#abort).

When a download from the toolbar or the cell menu fails, a message shows over the grid for 6 seconds (an element with `role="alert"`, not a browser `alert()` dialog), and `export-error` fires with `{ format: "csv", error }`. See [export error handling](/docs/import-export/xlsx-export/#errors-and-built-in-actions).

## See also

- [XLSX export](/docs/import-export/xlsx-export/)
- [Editing and clipboard](/docs/features/grid/editing-and-clipboard/)
- [`fromCsv`](/docs/api/core/from-csv/)
- [`toCsv`](/docs/api/core/to-csv/)
- [`toTsv`](/docs/api/core/to-tsv/)
