---
title: CSV and TSV
headTitle: CSV and TSV import and export
description: Open CSV and TSV files of any delimiter and encoding, see what was guessed, and write sheets back as CSV or TSV, without the optional XLSX package.
order: 30
icon: file
---

`openCsv` turns a file into a workbook that a grid can show:

```ts compile title="Open a CSV file"
import { createGrid, initSheetwrite, openCsv } from "@sheetwrite/core";

await initSheetwrite();

async function show(file: File, container: HTMLElement) {
  const { workbook, problems } = await openCsv(file);
  for (const problem of problems) console.warn(problem.at, problem.message);
  return await createGrid(container, { workbook });
}
```

In a grid that is already on the page, the file replaces the workbook, as Excel's Open does. The grid owns the new workbook from then on, so there is nothing to dispose:

```ts compile title="Open a CSV file in the current grid"
import { type Grid, openCsv } from "@sheetwrite/core";

async function open(grid: Grid, file: File) {
  await grid.importWorkbook(async (signal) => (await openCsv(file, { signal })).workbook);
}
```

`exportCsv` writes a sheet:

```ts compile title="Write a CSV file"
import { exportCsv, type Store } from "@sheetwrite/core";

async function save(workbook: Store): Promise<Blob> {
  const file = exportCsv(workbook, { delimiter: ";" });
  return new Response(file.stream).blob();
}
```

Both work in the browser, in a worker and on a server, and need only `@sheetwrite/core`. In a grid, `grid.downloadCsv("sales.csv")` downloads the active sheet.

[Try it live: CSV / TSV lab](/showcases/interoperability/#delimited).

## Import a file from the ribbon

With `config: { ribbon: true }`, your users choose **File › Import CSV** and pick a file. A window shows its first rows with each column's type, and lets them correct the encoding, the delimiter, the type detection and the language of the numbers and dates. **Load** replaces the workbook, which can't be undone, so the window offers to export the current one first.

`grid.actions.importCsv()` runs the same command from your own button. The command appears only where a file can replace the workbook: in a grid that can be edited and created its own store.

## Look before you import

`previewCsv` reads only the start of a file and imports nothing. It returns the delimiter, the encoding, the type of each column, the first rows as written, and the problems found so far:

```ts compile title="Preview a file"
import { initSheetwrite, previewCsv } from "@sheetwrite/core";

await initSheetwrite();
const preview = await previewCsv("id;price\n00123;1,5\n", { locale: "de-DE" });
console.log(preview.delimiter); // ";"
console.log(preview.columns.map((column) => column.typeBelowFirstRow)); // ["text", "number"]
```

A preview cancels the stream it reads. Open a new one for the import.

## What is read

| Part | What `openCsv` does |
| --- | --- |
| Source | A `File`, `Blob`, bytes, a stream of bytes, or a string. |
| Delimiter | Finds comma, semicolon, tab or pipe, or takes the one a `sep=;` line names. `delimiter` sets any ASCII character. `delimiterFrom` in the result says how it was found. |
| Encoding | Follows a byte order mark. Without one, it recognizes UTF-8 and UTF-16, and reads other bytes as Windows-1252 and reports that. `encoding` sets it. |
| Lines | End at CRLF, LF or CR, also mixed. An empty line is an empty row. |
| Quotes | A quoted field can hold delimiters, line breaks and doubled quotes. Quotes that a value doesn't need mark it as text: `"00123"` stays text and `""` is an empty text, while nothing between two delimiters is a blank cell. In a file that quotes every value, as some databases write it, quotes have no meaning. |
| First row | Goes into cells like every other row. |

## What fields become

By default, numbers, dates with a year, times, percentages, amounts, `TRUE` and `FALSE` are converted. Text that may be an identifier stays exact: `00123`, 16 digits or more, `2E3`, `MARCH1`. When a column starts with identifiers, all of it stays text. A number whose separators don't fit the `locale` stays text too: `3,14159` in `en-US` is not 314159.

| Option | Effect |
| --- | --- |
| `fieldConversion: "likeExcel"` | Reads every field as Excel does when it opens the file: `00123` becomes 123, and text that starts with `=` becomes a formula. |
| `fieldConversion: "textOnly"` | Keeps every field as text. |
| `columnRules: ["text", "number", "date", "boolean", "auto", "skip"]` | Gives each column, by position, a type, leaves it to `fieldConversion` (`"auto"`) or leaves it out (`"skip"`). A field that doesn't fit stays text and is reported. |
| `locale: "de-DE"` | Reads `1.234,5` and `31.12.2024` as that locale writes them. The default is `en-US`. Month names are read in English, and formulas as `=SUM(1.5,2)`, in every locale. |
| `quotedFieldConversion: "keepText"` | Keeps every quoted field as text, also `"1,234.50"`, whose comma needs the quotes. |
| `quotedFieldConversion: "infer"` | Ignores quotes, as Excel does. `fieldConversion: "likeExcel"` implies it. |

## Problems

Nothing is dropped or guessed without a word. Each entry of `problems` has a stable `code`, the first cell it concerns in `at`, and a `hint`. When there are more cells, `count` says how many and `places` names the first ten:

| Code | Meaning |
| --- | --- |
| `guessed-delimiter`, `guessed-encoding` | The file didn't settle it. Set the option if the result looks wrong. |
| `rows-left-out` | The file has more rows than `limits.maxRows`, and `rowsPastLimit: "leaveOut"` kept the first ones. |
| `not-converted` | Cells of a column that don't have its type. |
| `invalid-character` | Bytes that are no character in the encoding; the cell has `�` there. |
| `text-after-quote` | Text after a closing quote, such as `"b"c`. The cell holds `bc`. |
| `unclosed-quote` | A quote that never closes, so its field holds the rest of the file. |
| `uneven-row` | Rows with more or fewer fields than the first one. |
| `long-text` | Texts longer than the 32,767 characters a cell in Excel holds. The cell keeps them whole. |
| `binary-data` | The start of the file has zero bytes, which text doesn't have. It may be another kind of file with a CSV name. |
| `formula-like-text` | Export: text that starts with `=`, `+`, `-` or `@`. With `prefixFormulaLikeText`, every text that got a `'`. |
| `missing-character` | Export: characters the encoding lacks, written as `?`. |

## Write a file

`exportCsv` writes the file while you read it, once: as a `stream` or, with `readAllText()`, as a string. `reportAfterRead` settles when the file is read to its end:

```ts compile title="Write TSV and check the result"
import { exportCsv, type Store } from "@sheetwrite/core";

async function tsvOf(workbook: Store): Promise<string> {
  const file = exportCsv(workbook, { delimiter: "\t", byteOrderMark: false });
  const text = await file.readAllText();
  const { dataRowCount, omittedByView } = await file.reportAfterRead;
  console.log(`${dataRowCount} rows, ${omittedByView.rowCount} hidden ones left out`);
  return text;
}
```

| Option | Default |
| --- | --- |
| `sheet` | The active sheet. |
| `scope` | `"displayedCells"`: the cells in use without hidden and filtered rows and columns, in the order of the view's sort. `"allUsedCells"` writes all of them in the sheet's own order. `{ range }` writes a range whole, hidden cells too. |
| `content` | `"values"`: every digit, and dates as `2024-01-02`. `"displayText"` writes the text the cells show, as Excel does. `"formulaText"` writes formulas where cells have them. |
| `delimiter`, `lineEnd` | `","` and `"crlf"`. |
| `encoding`, `byteOrderMark` | `"utf-8"` with a byte order mark, which Excel needs to recognize UTF-8. |
| `headerRow` | None. A list of texts is written as the first row. A data grid's own export writes the column names it shows. |
| `prefixFormulaLikeText` | `false`: text is written exactly as it is. See [Text that looks like a formula](#text-that-looks-like-a-formula). |

If the workbook changes while the file is written, the export fails with the code `export-failed` instead of mixing old and new cells. It is safe to try again.

## Text that looks like a formula

A spreadsheet app may run text such as `=1+1` as a formula when it opens the file. Set `prefixFormulaLikeText: true` when the file holds text typed by people you don't trust and will be opened in a spreadsheet app. It puts `'` before text that starts with `=`, `+`, `-`, `@`, a tab or a carriage return, so the file no longer holds the exact text. Numbers stay as they are, negative ones too.

With or without the option, `problems` in the report has a `formula-like-text` entry with the number of these cells and the first ten of them. Copying cells writes text exactly as it is too; to get the `'`, export the range with `delimiter: "\t"` and `prefixFormulaLikeText: true`.

## Export, then import

Read an exported file with `quotedFieldConversion: "keepText"`, and it comes back as the same values and types, with these exceptions:

- Formulas come back as their values, unless you write with `content: "formulaText"` and read with `fieldConversion: "likeExcel"`.
- Blank rows and columns after the last used cell are not in the file.
- Number formats, styles, names and other sheets are not part of CSV. Dates come back in the locale's short format.

## Limits and cancelling

`openCsv` accepts up to 1,048,576 rows, 16,384 columns, 20,000,000 cells and 1 MiB per field. Past a limit it fails with the code `resource-limit` and names the cell. `limits` changes them. With `rowsPastLimit: "leaveOut"`, a file with too many rows opens with its first ones, and `problems` says that rows are missing. To show all of a larger table, use a [datasource](/docs/features/data/datasources/).

Reading and writing work in short turns, so the page stays usable. `onProgress` reports rows and bytes. `signal` stops the work: the promise or the stream then fails with the signal's reason, and an import leaves nothing behind.

## See also

- [Large files and streaming](/docs/import-export/large-files-and-streaming/)
- [Editing and clipboard](/docs/features/grid/editing-and-clipboard/)
- [`openCsv`](/docs/api/core/open-csv/)
- [`previewCsv`](/docs/api/core/preview-csv/)
- [`exportCsv`](/docs/api/core/export-csv/)
