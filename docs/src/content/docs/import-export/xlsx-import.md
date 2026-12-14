---
title: XLSX import
headTitle: Import Excel XLSX files in JavaScript
description: Open Excel XLSX files as whole workbooks or as plain tables, with an explicit warning for anything that does not come through.
---

## Open a file from the ribbon

Install the XLSX add-on with `initSheetwrite({ addons: [xlsxAddon()] })`, then create a grid with
`config: { ribbon: true }`. Your users choose **File › Import XLSX** and pick an `.xlsx` file. The
command only appears when the add-on is installed. From the keyboard, move through the ribbon
with the arrow keys and press Enter or Space; the command's accessible name is **Import XLSX**.

Import replaces the whole workbook, not just the selection. The grid, its ribbon and toolbar,
your settings and your event listeners stay. The new workbook opens on the sheet it was saved
on, with the selection and scroll position reset. Undo and redo history is cleared, and the
import itself cannot be undone, as with Excel's Open command. Save or export the old workbook
first if you need it.

If reading the file fails, or the user cancels, the old workbook and its history stay as they
were. Starting a new import cancels the one in progress, and so does destroying the grid. The
command, its file picker and the import code load the first time they are used. Without the
add-on, Sheetwrite never loads the XLSX code at all.

## Replace a document through the API

```ts compile title="Open an XLSX file in the current grid"
import { fromXlsxWorkbookFile, type Grid, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

declare const grid: Grid;
declare const file: File;
await grid.importWorkbook((signal) => fromXlsxWorkbookFile(file, { signal }));
```

Pass a snapshot directly with `await grid.importWorkbook(snapshot)`. To read the file
asynchronously, pass a function that receives an `AbortSignal`, and pass that signal on to the
reader so a newer import can stop it. You can also pass your own signal as the second argument:
`{ signal: controller.signal }`. A cancelled import never replaces the current workbook, even if
its result arrives late.

The grid checks and loads the new workbook into a separate store before it swaps it in. Once the
swap succeeds, it frees everything the old workbook used: its memory in the engine, undo history,
caches, search results and copied cells.

Import works only when the grid created its own store, has no data source and can be edited. A
grid you gave a store or a data source refuses import, because your code manages those. Import is
also refused while the grid is connected for collaboration, even offline or reconnecting.
Disconnect first. Then share the imported workbook as a new collaborative document: the import is
not sent to the old one.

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

The snapshot keeps the formula `=SUM(A1:A2)`, not just its last result.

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

## Choose how to import

| Function | Input | Result |
| --- | --- | --- |
| `fromXlsxWorkbook(data, options?)` | `ArrayBuffer` or `Uint8Array` | `Promise<WorkbookSnapshot>`: the whole workbook, as far as Sheetwrite supports it, with no header row added. |
| `fromXlsxWorkbookFile(file, options?)` | `File` or `Blob` | The same snapshot, without reading the whole compressed file into memory first. |
| `fromXlsxTable(data, options?)` | `ArrayBuffer` or `Uint8Array` | `Promise<ColumnarData>`: one table, with headers from the first row and each cell's value. |

Table import reads `TRUE` and `FALSE` as booleans. It is for reading a table, not for opening and saving a workbook. See the [fidelity table](/docs/import-export/xlsx-export/#workbook-interchange) for what a workbook keeps.

Formulas import as formulas, and `SheetwriteStore.fromSnapshot` calculates them again. Import also keeps [the parts of the file Sheetwrite does not model](/docs/import-export/kept-parts-and-round-trips/), so they are written back on save.

## Default font

Import keeps the workbook's default font, the font of Excel's Normal cell style, as `workbook.defaultFont`: its family and its size in CSS pixels (11pt is `11 * 96 / 72`). It is Aptos Narrow 11 in files from Excel 365, Calibri 11 from Excel 2007 to 2021, Arial 10 from Excel 97 to 2003, and 等线 11 or 宋体 11 from Chinese-locale Excel and WPS. Cells whose font has the same family and size get no `fontFamily` or `fontSize` of their own, so they follow it. The grid draws them in it, as Excel does; see [the workbook default font](/docs/features/formatting/styles/#the-workbook-default-font).

Excel counts column widths in characters of the default font's widest digit, so import converts them with that font: a column 9 characters wide is 63 px in a Calibri 11 workbook and 72 px in an 等线 11 one, as Excel shows them.

A file Sheetwrite wrote for a workbook without a default font imports without one, as long as its Normal font is still the Calibri 11 that export wrote. A family that a cell style cannot name, such as one with a comma, leaves the workbook without a default font.

## Warnings

`onWarning` receives an `XlsxWorkbookWarning` with a `code`, a `message`, and, where they apply, the `sheet`, `cell`, `name` and `part`. Rich text that becomes plain text warns with `rich-text`. A conditional formatting rule Sheetwrite cannot show warns with `format-loss`. Other features that are dropped warn with codes such as `unsupported-feature`. A formula that Excel refuses when typed, such as `=COUNTIF(1,1)` or `=SUM()`, or that does not parse, is dropped with a `formula-loss` warning. The cell keeps the value the file saved, as in Excel when it opens such a file. An import that succeeds can still have lost something, so read the warnings.

Supported hyperlinks, conditional formats, tables, data validation and notes import from files made by Excel and other apps too, not only from files Sheetwrite wrote. Anything unsupported still warns. The [checked compatibility results](/docs/reference/compatibility-results/) show, for each file and each app that made it, what is calculated, kept, flattened, warned about or unsupported.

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

Every import function takes `XlsxWorkbookOptions`. A missing XLSX add-on and an unreadable file fail with a `SheetwriteError`. A file past one of the resource limits fails with an `XlsxResourceError`, which `isSheetwriteError` also accepts. Check the error's `code` rather than its message. For files you do not trust, set [resource limits](/docs/import-export/large-files-and-streaming/#resource-limits) and allow cancelling.

## See also

- [XLSX export](/docs/import-export/xlsx-export/)
- [Large files and streaming](/docs/import-export/large-files-and-streaming/)
- [LibreOffice compatibility](/docs/import-export/libreoffice-compatibility/)
