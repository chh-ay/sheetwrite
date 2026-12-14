---
title: XLSX export
headTitle: Export to Excel XLSX in JavaScript
description: Save a Sheetwrite workbook as an Excel XLSX file, with its formulas, formatting and sheets, or download one sheet as a simple table.
---

To save the current sheet as an Excel file your users can download, install the XLSX add-on and
call `grid.exportXlsx`:

```ts prelude="core" partial="requires an initialized grid" title="Download the active table"
import { initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

await grid.exportXlsx("sales.xlsx");
```

For columns named Customer and Total with one row `Ada, 120`, the file opens in Excel as:

<div class="sw-grid-result">

| Customer | Total |
| --- | --- |
| Ada | 120 |

<figcaption><code>sales.xlsx</code>: a header row from the column names, then the data</figcaption>

</div>

[Try it live: export the workbook](/showcases/interoperability/#xlsx).

<details>
<summary>Full setup</summary>

Install the optional package on the path that needs XLSX:

```sh verify title="Install XLSX"
npm install @sheetwrite/xlsx
```

To save every sheet of a grid, with formulas and without an added header row, use the workbook functions:

```ts prelude="core" partial="requires an initialized grid" title="Save all sheets and observe warnings"
import {
  downloadBytes, toXlsxWorkbook, initSheetwrite, type XlsxWorkbookWarning,
} from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

const warnings: XlsxWorkbookWarning[] = [];
const bytes = await toXlsxWorkbook(grid.exportSnapshot(), {
  maxCells: 250_000,
  onWarning: (warning) => {
    warnings.push(warning);
    console.warn(warning.code, warning.message);
  },
});
// Lists what the file would lose, such as Data Model tables from Excel, and asks first
if (await grid.confirmXlsxExport(warnings)) {
  downloadBytes(bytes, "workbook.xlsx",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
}
```

`grid.confirmXlsxExport(warnings)` asks the user before a save that would lose something the opened file had, as Excel's compatibility checker does. It lists each warning marked `lost` (such as `model-loss`, a Data Model table that only Excel's model had), and Cancel writes nothing. Without it, you hear about the loss only through `onWarning`.

</details>

## Table interchange

`toXlsxTable(workbook, store, options?)` returns `Promise<Uint8Array>`, and `grid.exportXlsx` uses it. It writes only the active sheet, adds a header row from the column names, and writes each formula's value instead of the formula. Styles, borders, number and date formats, merged cells, column widths and row heights are kept. Frozen panes, the active sheet and names are not part of a table file.

## Workbook interchange

`toXlsxWorkbook(snapshot, options?)` returns `Promise<Uint8Array>` from the same `WorkbookSnapshot` you save with. It does not add a header row.

Formulas in cells and in names are written in Excel's file spelling. For example,
`=LET(x,1,x+1)` is written as `_xlfn.LET(_xlpm.x,1,_xlpm.x+1)`, and import turns it
back into what the user typed. All the distinct formulas of a workbook are converted
at once. A workbook with no formulas, or only names of ranges, does not load the
formula engine.

A formula whose result is an array, such as `=SEQUENCE(3)` or `=A1:A3`, is
written as an Excel dynamic array (`cm="1"`, `<f t="array">` and the
`xl/metadata.xml` part), so Excel spills it instead of showing `=@SEQUENCE(3)`.
Exporting a grid also writes each spill's range and the values in the cells it
covers, as Excel does. Formulas with one value stay plain. Import reads Excel's
dynamic arrays back as formulas that spill.

| Feature | Workbook result |
| --- | --- |
| Worksheets, order and active sheet | Preserved. |
| Formula source, including cross-sheet formulas | Preserved; requests full recalculation on open. Exported from a grid or store, each formula also carries its current value, as Excel writes it, so previews, Protected View and readers that don't calculate show it. A circular reference is written as 0, as Excel shows it; a value still loading is left for Excel to calculate. A formula the engine refuses, one that does not parse or a call Excel refuses at entry such as `=ROW(1)`, is written as its current value with a `formula-loss` warning, since Excel would remove it when it opens the file. A formula that Excel calculates every time it calculates is marked as Excel marks it (`ca="1"`, and `aca="1"` on a dynamic array): a volatile one, such as `NOW`, `TODAY`, `RAND`, `RANDBETWEEN`, `OFFSET`, `INDIRECT`, `CELL` or `INFO` anywhere in the formula, a circular reference, a blocked spill, and every formula that reads one of them. |
| Error values | Written as Excel 365 saves them. A typed or calculated `#SPILL!` or `#CALC!` is written as `#VALUE!` with a rich value (the `xl/richData` parts) that holds the error, and for a formula, why it shows it: the size a blocked spill would cover and whether a merge, a table or the sheet's edge blocks it, why a `#CALC!` has no result (an empty array, a nested array or a LAMBDA nothing calls), or that the error came from another cell. A typed `#GETTING_DATA` is written as `#N/A`, as Excel saves it. |
| Styles, borders, number/date formats, merges, dimensions and frozen panes | Preserved, with Excel's underline styles, diagonal borders, pattern fills and gradient fills. |
| Sheet zoom, Sheet Right-to-Left and split panes | Preserved in each sheet's view. |
| Workbook default font (`workbook.defaultFont`) | Written as the Normal style's font (font 0), and as the family and size of every cell font that sets none. A workbook without one is written in Calibri 11. Column widths are written in characters of the default font's widest digit, and the default row height is its row height, as Excel computes them. |
| Named ranges and native booleans | Preserved. A sheet's `Print_Area` and `Print_Titles` names are written as Excel's `_xlnm.Print_Area` and `_xlnm.Print_Titles`. |
| HTTP, HTTPS and mailto hyperlinks, and internal range hyperlinks | Preserved, with stable IDs in Sheetwrite metadata. |
| Supported ordered conditional formats | Native rules preserve priority and stop behavior. |
| Tables | Autofilter rules, sort state, calculated-column formulas and totals-row functions round-trip. An in-place sort of a table body records the table sort state, as Excel does. |
| Sorting | An in-place sort writes the cells in their sorted rows, so the file opens sorted. A view sort writes the cells in source order and the worksheet `sortState`; Sheetwrite reads it back from its own metadata. An imported worksheet `sortState` is kept and written back, but not applied. |
| AutoFilter | The sheet's AutoFilter is written as a worksheet `autoFilter` with its value lists and custom, blank and non-blank conditions, and the `_xlnm._FilterDatabase` name. The rows it hides are written hidden, so Excel opens the file filtered. A grid or store export reads them from its engine. A plain `WorkbookSnapshot` export with an active filter loads the snapshot into a temporary engine to find them, which costs about as much as loading the workbook (about 190 ms for 100,000 rows of three columns), so a host with a live grid or store should export from it. View filters without an AutoFilter stay in Sheetwrite metadata. |
| Validation | Kept in Sheetwrite's own data in the file. Supported list, number, date and text-length rules are also written as Excel data validation. |
| Protected ranges | Kept in Sheetwrite's own data in the file. They are not written as Excel sheet protection. |
| Cell notes | Kept in Sheetwrite's own data, and written as Excel notes. |
| Row groups | Kept in Sheetwrite's own data, and written as Excel row outlines with their hidden and collapsed state. Excel's outlines go at most seven levels deep. |
| Rich text | The text is kept, as plain text; a warning says so. |
| Parts of the file Sheetwrite does not model | [Kept and written back, following set rules for edits](/docs/import-export/kept-parts-and-round-trips/), not dropped. |

Every Excel feature the file cannot keep is reported through `onWarning` (`XlsxWorkbookWarning`). Show these warnings to your users when it matters that nothing is lost. [Conditional formats on import](/docs/import-export/xlsx-import/#conditional-formats) lists which rules are supported.

A workbook without a default font is written in Calibri 11, not in Aptos Narrow 11, Excel 365's default for new workbooks. Aptos Narrow is a cloud font that Excel 2007 to 2021, LibreOffice and Google Sheets don't have, while Calibri comes with every Office and has a metric-compatible substitute (Carlito) elsewhere. Both draw digits 7 px wide at 11pt, so column widths are the same either way, and such a workbook exports the same bytes as in 0.7.

## Errors and built-in actions

`grid.exportXlsx(...)` fails when the XLSX add-on is not installed or the file cannot be written, and passes on the original error. The four import and export functions that work on whole files in memory are async. A missing add-on and a failure to read or write fail with a `SheetwriteError`; check its `code`, not its message. A file past a resource limit fails with an `XlsxResourceError`, which `isSheetwriteError` also accepts.

When an export from the toolbar or the cell menu fails, a message shows over the grid for 6 seconds (an element with `role="alert"`, not a browser `alert()` dialog), and one `export-error` event fires with `{ format: "csv" | "xlsx", error }`:

```ts prelude="core" partial="requires an initialized grid" title="Observe built-in failures"
grid.on("export-error", ({ format, error }) => {
  console.error(`${format} export failed`, error);
});
```

`grid.actions.exportXlsx()` returns a promise that resolves when the command finishes, also when the export fails. While an export runs, the built-in buttons show that they are busy and ignore further clicks.

## XLSX backends

`@sheetwrite/core` and the framework components never load the XLSX code on their own. Install the XLSX add-on before you call an XLSX function or use the toolbar's Excel buttons. If it is missing, the error names both steps: install `@sheetwrite/xlsx`, then call `initSheetwrite({ addons: [xlsxAddon()] })`.

Importing `@sheetwrite/xlsx` has no side effects, and installing the add-on twice does nothing more. Your own add-on can also replace one part of the XLSX support, such as table export:

```ts compile title="Install the XLSX add-on or a custom table exporter"
import { initSheetwrite, type SheetwriteAddon } from "@sheetwrite/core";
import { sheetwriteTableExportBackend, xlsxAddon } from "@sheetwrite/xlsx";

const auditedExport: SheetwriteAddon = {
  name: "audited-export",
  setup(context) {
    context.xlsx({ tableExport: sheetwriteTableExportBackend });
  },
};

// Later add-ons in the list replace the roles that earlier ones set.
await initSheetwrite({ addons: [xlsxAddon(), auditedExport] });
```

To replace a part, implement `XlsxWorkbookBackend`, `XlsxTableExportBackend` or `XlsxTableImportBackend`. `@sheetwrite/xlsx` is the only package that implements them. It reads and writes the file format itself, with resource limits, and uses `fflate` for ZIP compression. Import unzips with the runtime's `DecompressionStream` when there is one. If that rejects a file inside the ZIP, `fflate` reads it again and decides, so the same files import in every runtime.

## Options and limits

Every XLSX function takes `XlsxWorkbookOptions`: `maxCells`, `resourceLimits`, `signal`, `onWarning` and `powerQuery` (to read and write saved Power Query queries). Read [resource limits and streaming](/docs/import-export/large-files-and-streaming/#resource-limits) before you raise a limit. An export that is not streamed holds the whole file in memory.

Export also takes `compression`, which import ignores:

| `compression` | Result |
| --- | --- |
| `"deterministic"` (default) | The bundled `fflate` codec compresses the file. One workbook gives the same bytes in every runtime. |
| `"native"` | The runtime's `CompressionStream` compresses the file where it has one, `fflate` elsewhere. Export is faster: measured before release 0.7.0, a 50,000-row workbook took 12% less time in Bun and 29% less in Node. The compressed bytes differ between runtimes and can change when the runtime is updated. |

With either value the file holds the same parts, and Excel reads the same workbook from it. Use `"native"` when export speed matters more than identical bytes, for example for downloads; keep the default when you compare or hash saved files. `toXlsxWorkbook`, `toXlsxWorkbookStream`, `toXlsxTable` and `toXlsxTableStream` all take it.

## See also

- [XLSX import](/docs/import-export/xlsx-import/)
- [CSV and TSV](/docs/import-export/csv-and-tsv/)
- [Detailed compatibility evidence](/docs/reference/compatibility-results/)
- [`@sheetwrite/xlsx` API](/docs/api/xlsx/)
- [`toXlsxWorkbook`](/docs/api/core/to-xlsx-workbook/)
