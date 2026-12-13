---
title: XLSX export
headTitle: Export to Excel XLSX in JavaScript
description: Download an active-sheet table or save a workbook with formulas and supported formatting.
---

```ts prelude="core" partial="requires an initialized grid" title="Download the active table"
import { initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

await grid.exportXlsx("sales.xlsx");
```

For columns named Customer and Total with one row `Ada, 120`, the table file opens as:

<div class="sw-grid-result">

| Customer | Total |
| --- | --- |
| Ada | 120 |

<figcaption><code>sales.xlsx</code>: synthesized headers, then data</figcaption>

</div>

[Try it live: export the workbook](/showcases/interoperability/#xlsx).

<details>
<summary>Full setup</summary>

Install the optional package on the path that needs XLSX:

```sh verify title="Install XLSX"
npm install @sheetwrite/xlsx
```

Use the workbook API to save every sheet of a grid without adding a header row:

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

`grid.confirmXlsxExport(warnings)` asks the user, as Excel's compatibility checker does, before a save that loses what the opened file held: each warning with `lost` (such as `model-loss`, a Data Model table only Excel's model had) is listed, and Cancel writes nothing. Without it, the loss arrives only through `onWarning`.

</details>

## Table interchange

`toXlsxTable(workbook, store, options?)` returns `Promise<Uint8Array>`. `grid.exportXlsx` uses this contract: active sheet only, synthesized first-row column headers, and resolved scalars instead of formula source. Styles, borders, number/date formats, merges, column widths and row heights are preserved on active-sheet export. Frozen panes, active worksheet state and names are not table round-trip state.

## Workbook interchange

`toXlsxWorkbook(snapshot, options?)` returns `Promise<Uint8Array>` from the same `WorkbookSnapshot` used by persistence. It does not synthesize a header row.

Cell formulas and defined-name formulas use the same engine-owned Excel
spelling. For example, `=LET(x,1,x+1)` is written as
`_xlfn.LET(_xlpm.x,1,_xlpm.x+1)`. Import restores the editor source.
All distinct formulas are converted in one batch per workbook. Literal-only
workbooks and workbooks with only range names do not load the formula engine.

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
| Validation | Sheetwrite metadata preserved; supported list/numeric/date/text-length rules also emit native Excel validation. |
| Protected ranges | Metadata preserved; no Excel sheet-protection claim is made. |
| Cell notes | Metadata preserved and native Excel notes emitted. |
| Row groups | Preserved in metadata and emitted as native row outlines with hidden/collapsed state; native outline depth is capped at seven. |
| Rich text | Display text preserved; structured warnings report flattening. |
| Unmodelled package parts | [Kept under explicit edit rules](/docs/import-export/kept-parts-and-round-trips/), not automatically discarded. |

Every dropped native feature is reported through `onWarning` (`XlsxWorkbookWarning`). Surface these warnings when fidelity matters. [Import limits and conditional-rule support](/docs/import-export/xlsx-import/#conditional-formats) describe the supported subset.

A workbook without a default font is written in Calibri 11, not in Aptos Narrow 11, Excel 365's default for new workbooks. Aptos Narrow is a cloud font that Excel 2007 to 2021, LibreOffice and Google Sheets don't have, while Calibri comes with every Office and has a metric-compatible substitute (Carlito) elsewhere. Both draw digits 7 px wide at 11pt, so column widths are the same either way, and such a workbook exports the same bytes as in 0.7.

## Errors and built-in actions

`grid.exportXlsx(...)` rejects when the XLSX add-on is not installed or encoding fails, and preserves the codec error. The four buffered table/workbook import/export functions are asynchronous. A missing add-on and codec failures reject with `SheetwriteError`; inspect `code`, not the installation message. Resource failures remain `XlsxResourceError` instances and satisfy `isSheetwriteError`.

Built-in toolbar and context-menu actions show a message over the grid for 6 seconds (an element with `role="alert"`, not a browser `alert()` dialog) and emit one `export-error` event with `{ format: "csv" | "xlsx", error }`:

```ts prelude="core" partial="requires an initialized grid" title="Observe built-in failures"
grid.on("export-error", ({ format, error }) => {
  console.error(`${format} export failed`, error);
});
```

`grid.actions.exportXlsx()` returns a promise that resolves after the command finishes, including when export fails. Built-in buttons ignore repeated starts for the same pending command and show a busy state.

## XLSX backends

Core and framework entry points do not resolve the optional codec. Install the XLSX add-on before invoking XLSX functions or framework toolbar actions. A missing backend error names both steps: install `@sheetwrite/xlsx`, then call `initSheetwrite({ addons: [xlsxAddon()] })`.

The root `@sheetwrite/xlsx` entry is side-effect free. Installing the add-on again is a no-op. A host can also give core its own backend for one role through its own add-on:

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

Hosts can implement `XlsxWorkbookBackend`, `XlsxTableExportBackend`, or `XlsxTableImportBackend` to replace a role. `@sheetwrite/xlsx` is the only concrete implementation package. Its bounded OOXML codec owns OPC part resolution, XML tokenization, styles and worksheet mapping over the audited compression primitive `fflate`. Import inflates ZIP entries with the runtime's `DecompressionStream` when it has one; when that rejects an entry, `fflate` reads the entry again and decides, so the files that import do not depend on the runtime.

## Options and limits

All XLSX paths share `XlsxWorkbookOptions`: `maxCells`, `resourceLimits`, `signal`, `onWarning` and `powerQuery` (the codec for saved Power Query queries). See [resource limits and streaming](/docs/import-export/large-files-and-streaming/#resource-limits) before increasing a budget. Buffered export holds its output in memory.

Export also takes `compression`, which import ignores:

| `compression` | Result |
| --- | --- |
| `"deterministic"` (default) | The bundled `fflate` codec compresses the file. One workbook gives the same bytes in every runtime. |
| `"native"` | The runtime's `CompressionStream` compresses the file where it has one, `fflate` elsewhere. Export is faster: in a November 2026 measurement before release 0.7.0, a 50,000-row workbook took 12% less time in Bun and 29% less in Node. The compressed bytes differ between runtimes and can change when the runtime is updated. |

With either value the file holds the same parts, and Excel reads the same workbook from it. Use `"native"` when export speed matters more than identical bytes, for example for downloads; keep the default when you compare or hash saved files. `toXlsxWorkbook`, `toXlsxWorkbookStream`, `toXlsxTable` and `toXlsxTableStream` all take it.

## See also

- [XLSX import](/docs/import-export/xlsx-import/)
- [CSV and TSV](/docs/import-export/csv-and-tsv/)
- [Detailed compatibility evidence](/docs/reference/compatibility-results/)
- [`@sheetwrite/xlsx` API](/docs/api/xlsx/)
- [`toXlsxWorkbook`](/docs/api/core/to-xlsx-workbook/)
