---
title: XLSX import
headTitle: Import Excel XLSX files in JavaScript
description: Open Excel XLSX files as whole workbooks or as plain tables, with an explicit warning for anything that does not come through.
---

## Open a file from the ribbon

Install the XLSX add-on with `initSheetwrite({ addons: [xlsxAddon()] })` before you create a grid with `config: { ribbon: true }`.
Choose **File › Import XLSX**, then choose an `.xlsx` file in the browser's file
picker. Import XLSX is hidden when the XLSX add-on is not installed. Use the
ribbon's arrow-key navigation and Enter or Space to open the picker; the command
has the accessible name **Import XLSX**.

Import replaces the whole workbook, not the current selection. It keeps the grid,
its chrome, host configuration and event subscriptions. The imported workbook
opens on its saved active sheet with a fresh selection and scroll position.
Successful import clears undo and redo. Import itself cannot be undone, like
Excel's Open command. Save or export the old document first if you need it later.

If parsing, validation or cancellation fails, the old document and history stay
intact. A new import aborts the previous import. Destroying the grid also aborts
import. The command and its file picker load the first time they are used, and
so does document replacement; core does not load the XLSX codec unless the host installs the add-on.

## Replace a document through the API

```ts compile title="Open an XLSX file in the current grid"
import { fromXlsxWorkbookFile, type Grid, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

declare const grid: Grid;
declare const file: File;
await grid.importWorkbook((signal) => fromXlsxWorkbookFile(file, { signal }));
```

Pass a snapshot directly with `await grid.importWorkbook(snapshot)`. For async
readers, pass a loader that receives an `AbortSignal`. Forward that signal to the
reader so a newer import can stop parsing. You can also pass a host signal as the
second argument: `{ signal: controller.signal }`. Late results from cancelled
loaders never replace the current document.

The grid validates and hydrates a separate store before it replaces the live
document. On success it releases the previous document's engine storage, undo
resources, read caches, search results and rich clipboard state.

Import needs an editable grid-owned store with no datasource. Grids with injected
stores or datasources reject import because the host owns those lifetimes.
Import is also blocked while a collaboration session is attached, even while
offline or reconnecting. Disconnect that session first. Use a new collaboration
session and document identity for the imported workbook; import is not broadcast
as a transaction to the old session.

```ts prelude="core" partial="bytes is an ArrayBuffer or Uint8Array from an XLSX file" title="Open a workbook"
import { fromXlsxWorkbook, SheetwriteStore, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

declare const bytes: ArrayBuffer | Uint8Array;
const snapshot = await fromXlsxWorkbook(bytes, {
  onWarning: (warning) => console.warn(warning.code, warning.message),
});
using importedStore = SheetwriteStore.fromSnapshot(snapshot);
// ... use the store. `using` frees its WASM memory when the scope ends; call
// `importedStore.dispose()` yourself for a store that outlives one scope.
```

For a workbook containing `10`, `20` and `=SUM(A1:A2)` in A1:A3, the imported grid evaluates:

<div class="sw-grid-result" data-caption="Imported worksheet: formula source retained in A3">

| 10 |
| --- |
| 20 |
| 30 |

</div>

The snapshot retains `=SUM(A1:A2)`, not a cached result or a raw formula handle.

[Try it live: import a source workbook](/showcases/interoperability/#fixtures).

<details>
<summary>Full setup</summary>

Install `@sheetwrite/xlsx` and its add-on on the import path. This complete example makes its own XLSX input:

```ts compile title="Import formula source from XLSX bytes"
import {
  fromXlsxWorkbook, initSheetwrite, SheetwriteStore, toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });
const source: WorkbookSnapshot = {
  schemaVersion: 1,
  workbook: { activeSheet: "s" },
  sheets: [{
    id: "s", name: "Sales", order: 0, rowCount: 3,
    columns: [{ key: "amount", header: "Amount", width: 100, type: "number" }],
    cells: [{ startRow: 0, startCol: 0, rowCount: 3, colCount: 1, cells: [
      { rowOffset: 0, colOffset: 0, value: { kind: "literal", value: 10 } },
      { rowOffset: 1, colOffset: 0, value: { kind: "literal", value: 20 } },
      { rowOffset: 2, colOffset: 0, value: { kind: "formula", src: "=SUM(A1:A2)" } },
    ] }],
  }],
};
const bytes = await toXlsxWorkbook(source);
const snapshot = await fromXlsxWorkbook(bytes, {
  onWarning: (warning) => console.warn(warning.code, warning.message),
});
using importedStore = SheetwriteStore.fromSnapshot(snapshot); // freed when the scope ends
console.log(importedStore.exportSnapshot().sheets[0]?.name); // Sales
```

</details>

## Choose an import contract

| Function | Input | Result |
| --- | --- | --- |
| `fromXlsxWorkbook(data, options?)` | `ArrayBuffer` or `Uint8Array` | `Promise<WorkbookSnapshot>`; preserves supported workbook state with no header synthesis. |
| `fromXlsxWorkbookFile(file, options?)` | `File` or `Blob` | Same snapshot contract, without first buffering the compressed file. |
| `fromXlsxTable(data, options?)` | `ArrayBuffer` or `Uint8Array` | `Promise<ColumnarData>`; one rectangular table with first-row headers and resolved scalars. |

Table import reads boolean literals. It is not a workbook round-trip API. See the [fidelity table](/docs/import-export/xlsx-export/#workbook-interchange) for supported workbook state.

Workbook formulas import as source. `SheetwriteStore.fromSnapshot` recompiles them into the selected formula engine; no raw handles enter the serialized snapshot. Import also keeps eligible [opaque parts](/docs/import-export/kept-parts-and-round-trips/).

## Default font

Import keeps the workbook's default font, the font of Excel's Normal cell style, as `workbook.defaultFont`: its family and its size in CSS pixels (11pt is `11 * 96 / 72`). It is Aptos Narrow 11 in files from Excel 365, Calibri 11 from Excel 2007 to 2021, Arial 10 from Excel 97 to 2003, and 等线 11 or 宋体 11 from Chinese-locale Excel and WPS. Cells whose font has the same family and size get no `fontFamily` or `fontSize` of their own, so they follow it. The grid draws them in it, as Excel does; see [the workbook default font](/docs/features/formatting/styles/#the-workbook-default-font).

Excel counts column widths in characters of the default font's widest digit, so import converts them with that font: a column 9 characters wide is 63 px in a Calibri 11 workbook and 72 px in an 等线 11 one, as Excel shows them.

A file Sheetwrite wrote for a workbook without a default font imports without one, as long as its Normal font is still the Calibri 11 that export wrote. A family that a cell style cannot name, such as one with a comma, leaves the workbook without a default font.

## Warnings

`onWarning` receives `XlsxWorkbookWarning` with `code`, `message`, and optional `sheet`, `cell`, `name` and `part`. Rich-text flattening uses `rich-text`; unsupported conditional rules use `format-loss`; dropped unmodelled features use structured warnings such as `unsupported-feature`. A cell formula Excel refuses at entry, such as `=COUNTIF(1,1)` or `=SUM()`, or one that does not parse, is dropped with a `formula-loss` warning and the cell keeps the value the file saved, as Excel does when it opens such a file. Do not assume that a successful import was lossless.

Supported native hyperlinks, conditional formats, tables, validation and notes are not all dropped merely because a file lacks Sheetwrite metadata. Unsupported content still produces warnings. The [checked compatibility results](/docs/reference/compatibility-results/) distinguish evaluated, preserved, flattened, warning and unsupported behavior by file and producer.

## Error values

An error cell imports as that error value. Excel saves `#SPILL!` and `#CALC!` as `#VALUE!` with a rich value that names the error, and import reads them back as `#SPILL!` and `#CALC!`. A rich value that names an error Sheetwrite has no equivalent for imports as the error saved in the cell, with an `unsupported-cell-value` warning. A formula's cached error is not read, since Sheetwrite calculates the formula.

## Defined names

Import reads each workbook and sheet-level defined name. A name that refers to one range becomes a range name. Any other definition, such as a constant, an error value or an expression, becomes a formula name that holds it. Excel writes a name that holds `#N/A` for each slicer and timeline, such as `Slicer_Region` or `NativeTimeline_OrderDate`, and `Sheet1!#REF!` for a name whose cells were deleted. These import as names, and a formula that uses one returns the error, as in Excel. The slicer and timeline parts themselves are kept for Excel; see [Excel slicers and timelines](/docs/import-export/kept-parts-and-round-trips/#excel-slicers-and-timelines).

A sheet's print area and print titles (`_xlnm.Print_Area` and `_xlnm.Print_Titles`) import as names scoped to their sheet, `Print_Area` and `Print_Titles`, as Excel's Name Manager lists them, and export as Excel's names again. Other reserved `_xlnm.` names, names with external references and names with an invalid `localSheetId` are dropped with warnings. So is a name that a store would refuse: its formula does not parse (Sheetwrite does not read a name qualified with a sheet, such as `=Sheet1!Rate`), it refers to a sheet the workbook does not have, or Sheetwrite does not accept its spelling. That warning has the code `unsupported-feature`, the name in `name`, and the reason in `message`; the rest of the workbook imports.

`SheetwriteStore.fromSnapshot` does not drop names. A snapshot that your code builds or saved with a name the engine refuses fails with an `invalid-snapshot` error whose `context.name` is that name, so a store never discards part of your data without telling you.

## Sheet views

Each sheet takes the view of the file's first window: its frozen panes, active cell, zoom (`Sheet.zoom`, from 0.1 to 4 for Excel's 10 % to 400 %), Sheet Right-to-Left (`Sheet.rightToLeft`) and split (`Sheet.split`: where the split bars sit, in CSS pixels, and the first cell of the pane below and right of them). Export writes them back in the sheet's `<sheetView>`. Frozen panes replace a split, as Excel keeps one or the other.

## Hyperlinks

Hyperlinks retain stable IDs in Sheetwrite metadata. Internal targets use stable sheet IDs: a sheet rename does not retarget a link. Removing the destination atomically removes inbound links; undo restores them with the sheet. Activating a link whose target no longer exists is refused.

External targets may be absolute `http://` and `https://` URLs with a host, as Excel saves them, and `mailto:` addresses. Every other scheme (`javascript:`, `vbscript:`, `data:`, `file:` and the rest), user names and passwords in a URL, control characters, malformed URLs and internal OOXML relationship traversal are rejected before document mutation or activation. Import drops such a link with a `hyperlink` warning; the same rule applies to `setHyperlink`, synced operations, pasted links and the ribbon's **Link** form.

Ctrl+click (Cmd+click on macOS), a tap on touch, the cell menu's **Open Hyperlink** and `grid.activateHyperlink()` emit `hyperlink-activate` with the target validated again, then follow the link as Excel does: an external target opens in a new tab with `noopener,noreferrer`, and an internal one selects its cells. A listener that calls `event.preventDefault()` follows the link itself, or not at all. Set `hyperlinkActivation: "event-only"` to only emit the event, `"internal-navigation"` to follow only internal targets, or `"disabled"` to suppress activation.

## Conditional formats

Rules run in array order. Earlier rules have style precedence. A matching `stopIfTrue` rule stops later rules from applying to that cell. Formula predicates are anchored at the rule range's top-left: relative A1 references move per cell; `$`-absolute components stay fixed.

A sheet supports at most 65,536 rules. One predicate formula is limited to 8,192 characters. Every SpreadsheetML rule type round-trips with priority and stop behavior: cell-value comparisons with all operators and reference operands, text, blank, error, date, top/bottom, average, duplicate and unique rules, colour scales, data bars and icon sets, with the Excel 2010 (x14) extensions of data bars and icon sets. x14 rules of other types and unrepresentable differential styles enter neither the live model nor the renderer; import emits a deterministic `format-loss` warning naming the dropped rule kind. See [Conditional formats](/docs/features/formatting/conditional-formats/#xlsx-import-and-export) for the mapping.

## Options and limits

Every import path uses `XlsxWorkbookOptions`. A missing XLSX add-on and codec errors reject with `SheetwriteError`; resource errors remain `XlsxResourceError` and satisfy `isSheetwriteError`. Read error `code` rather than matching installation text. Use [bounded resource options](/docs/import-export/large-files-and-streaming/#resource-limits), including cancellation, for untrusted files.

## See also

- [XLSX export](/docs/import-export/xlsx-export/)
- [Large files and streaming](/docs/import-export/large-files-and-streaming/)
- [LibreOffice compatibility](/docs/import-export/libreoffice-compatibility/)
