---
title: Kept parts and round trips
description: Charts, pivot tables, images and macros Sheetwrite cannot read are kept and saved back unchanged, with a warning when an edit means one must be dropped.
section: compatibility
order: 40
icon: restore
---

```ts prelude="core" partial="bytes contains an imported XLSX or XLSM file" title="Open and save without edits"
import { fromXlsxWorkbook, toXlsxWorkbook, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

declare const bytes: Uint8Array;
const options = {
  onWarning: (warning: import("@sheetwrite/core").XlsxWorkbookWarning) =>
    console.warn(warning.code, warning.message),
};
const snapshot = await fromXlsxWorkbook(bytes, options);
const saved = await toXlsxWorkbook(snapshot, options);
console.log(snapshot.workbook.xlsxSource?.graphs.length ?? 0);
```

The saved workbook keeps the cells Sheetwrite reads. Charts, pivot tables, pictures and macros that Sheetwrite cannot read are kept beside them as the file's original parts, not turned into cell values. Charts that the chart model can hold are not kept parts: import reads them into `Sheet.charts`, edits keep them, and export writes them again. Pictures are not kept parts either: import reads each into `Sheet.pictures`, with its image in `Workbook.media`, and export writes them as Excel's own pictures. A picture that Sheetwrite cannot show as Excel does stays a kept part: a linked, cropped, turned, flipped or grouped one, or one whose image is not a PNG, JPEG, GIF or SVG within the picture limits, a WebP among them, as Excel draws no WebP. Sheetwrite writes its own WebP pictures as their PNG. Pivot tables that Sheetwrite represents import as pivot definitions; see [XLSX saves](/docs/features/analysis/pivot-tables/#xlsx-saves). See [Charts in XLSX files](/docs/features/analysis/charts/#charts-in-xlsx-files).

| Operation | Result for a kept chart graph (a chart that the chart model cannot hold) |
| --- | --- |
| Open → save, no edits | Original compressed payload retained. |
| Change a cell → save | Graph dropped; structured warning reports loss. |
| Undo that cell edit → save | Dropped graph is not restored. |

[Try it live: workbook round-trip and warnings](/showcases/interoperability/#xlsx).

<details>
<summary>Full setup</summary>

Use the [complete import setup](/docs/import-export/xlsx-import/) to obtain a snapshot, or read bytes from a file input on your page. Keep the imported snapshot's `workbook.xlsxSource` when you save it. It is plain JSON, so you do not need to keep the original file as well.

```ts compile title="Round-trip a host-selected file"
import { fromXlsxWorkbookFile, toXlsxWorkbook, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

const input = document.querySelector<HTMLInputElement>('input[type="file"]');
const file = input?.files?.[0];
if (!file) throw new Error("Choose an XLSX or XLSM file first");
const snapshot = await fromXlsxWorkbookFile(file, {
  onWarning: (warning) => console.warn(warning.code, warning.message),
});
const saved = await toXlsxWorkbook(snapshot, {
  onWarning: (warning) => console.warn(warning.code, warning.message),
});
console.log(saved.byteLength);
```

</details>

## Parts Sheetwrite does not model

Import stores eligible parts in `snapshot.workbook.xlsxSource`. Each part keeps its original compressed ZIP payload and is written back byte for byte without recompression. Only opaque parts are kept, never worksheet XML. Verification inflates bounded chunks and discards them; only relationships are parsed.

The payload is base64-encoded so it can be saved as JSON: about four thirds of its compressed size, plus a small, limited description of how the parts connect.

| Kept part graph | Kept on save when |
| --- | --- |
| VBA project (`.xlsm`), customXml items, XML maps, data connections, theme, core and custom document properties | Always: they do not read cells. Macro workbooks retain the macro content type. |
| Pictures that Sheetwrite cannot show, other drawings without charts, single-cell XML tables | Their sheet still exists and no row or column on it was inserted, removed, moved, resized, hidden or merged. |
| Charts that the chart model cannot hold, and pivot tables that Sheetwrite cannot represent, with their caches | No cell on any sheet changed, no sheet was renamed or removed, and no defined name changed. For a pivot table over Excel's data model or another connection: no row or column on its own sheet was inserted, removed, moved, resized, hidden or merged. |
| Excel slicers and timelines, with their caches | What they filter is still kept, and so is their sheet's drawing. See [Excel slicers and timelines](#excel-slicers-and-timelines). |
| Excel's data model | Nobody changed the data model itself. See [Excel data model](#excel-data-model). |
| Query tables | Their table still has the columns the query fills, and the data connections are kept. See [Query tables](#query-tables). |

Shared parts such as a pivot and its cache form one graph: they are kept or dropped together. A kept PivotTable that the export drops, such as Excel's own PivotTable over its data model, is lost from the file, and its last values stay as cells; its warning carries `lost`, so `grid.confirmXlsxExport(warnings)` lists it before the file is written ([Export to XLSX](/docs/import-export/xlsx-export/)).

A drawing that holds both charts or pictures that Sheetwrite reads and other objects is split. The charts go to `Sheet.charts` and the pictures to `Sheet.pictures`, and the kept drawing keeps only the other anchors, with the images they show. On export, Sheetwrite pictures and charts go into the sheet's kept drawing, because a worksheet has only one drawing.

Power Query parts (the `DataMashup` customXml item and `xl/connections.xml`)
hold saved query definitions. They are kept only while `workbook.queries` is
unchanged since import. If a query was added, edited or removed, the kept M
would be stale. Export then drops these parts, writes output tables as values,
and reports a `query-loss` warning. With a Power Query codec, export writes new
parts for the current queries instead. See
[Power Query in XLSX](/docs/features/data/data-operations/#power-query-in-xlsx).

### Excel slicers and timelines

A PivotTable slicer or timeline whose PivotTables all import as [pivot definitions](/docs/features/analysis/pivot-tables/#xlsx-saves) imports as a live Sheetwrite slicer or timeline, and export writes it again as Excel's; see [Slicers and timelines](/docs/features/analysis/pivot-tables/#slicers-and-timelines). Other Excel slicers and timelines ([MS-XLSX](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/) sections 2.1.4, 2.1.5 and 2.3.2) are kept parts: slicers over a workbook table, and slicers or timelines over a PivotTable that stays an opaque part. A slicer or timeline cache names the table column or the PivotTables it filters, a slicers or timelines part holds the slicers of one sheet, and the sheet's drawing holds one shape for each slicer. Export lists the caches and the slicers parts again in the `extLst` of `workbook.xml` and of the sheet, and writes the table, column and sheet numbers of the saved file into the caches. Sheetwrite does not show these kept slicers or apply their filters; they work again when Excel opens the file.

A kept slicer or timeline is dropped with an `unsupported-feature` warning that names it, and its shape is removed from the drawing, when:

- The table column it lists was removed, or a kept pivot table it filters was dropped. A kept pivot table is dropped when any cell changes.
- Its sheet's drawing was dropped, for example because a row was inserted on that sheet.

The `Slicer_*` and `NativeTimeline_*` defined names that Excel writes for kept slicers import as names that hold `#N/A`, so formulas that refer to them still resolve; see [Defined names](/docs/import-export/xlsx-import/#defined-names). A dashboard sheet has its own [dashboard slicers](/docs/features/analysis/dashboards/#slicers).

### Query tables

A query table is a table that a data connection fills ([ECMA-376](https://ecma-international.org/publications-and-standards/standards/ecma-376/) Part 1, section 18.12). Import keeps its `queryTable` part, and export writes the table as a query table again, with the part's fields renumbered to the table's columns, so Excel can [refresh it](https://support.microsoft.com/en-us/office/refresh-an-external-data-connection-in-excel-1524175f-777a-48fc-8fc7-c8514b984440) from the kept `xl/connections.xml`. Sheetwrite does not refresh it. The part is dropped with a warning when the data connections were dropped, or when the table was removed or gained or lost a column that the query fills.

## Drops and warnings

Parts reached through a relationship into worksheet, table, styles or workbook parts are dropped because Sheetwrite rewrites those parts. External links that are not workbooks (DDE and OLE links), chart sheets, digital signatures and graphs whose relationships point outside the kept parts are also dropped with warnings.

`resourceLimits.maxPreservedBytes` defaults to 64 MiB of compressed data. A group of parts over this limit is dropped with a warning, so kept parts cannot grow without limit. This is distinct from hard input/decompression resource failures.

Kept parts retain their names and their own `.rels` bytes. New workbook, sheet and package relationship IDs point at them. Pivot caches are re-listed in `workbook.xml`, and slicer and timeline parts in the `extLst` of the workbook and their sheet; each kept part receives its content-type override. Relationship and content-type validity does not mean the graph is editable in Sheetwrite.

### Excel data model

Excel keeps its data model in a binary part (`powerPivotData`, [MS-XLDM](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-xldm/)). Import reads the model's active relationships from `x15:dataModel` in `workbook.xml` ([MS-XLSX](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/) sections 2.6.128–2.6.132); a relationship whose two model tables load worksheet tables becomes a [data model](/docs/features/analysis/data-model/) relationship, and each other relationship is reported. Import also reads the measures of the binary part's MDX script, as the data model page describes.

The binary part stays byte for byte as Excel wrote it until somebody changes the data model itself: a relationship, a measure, a calculated column, a hierarchy, a date table, a saved query, or a pivot over the model that needs a new column or summary. Moving, renaming, restyling or removing such a pivot doesn't count. Changed cells, notes and column widths are no reason to write it anew. Excel does the same: its model keeps the old rows until the next **Refresh All**. A worksheet table that the model loads can be renamed, or deleted while no pivot of the workbook reads it; the model keeps its rows.

Pivots over the model are written against Excel's own part, with the names that its tables have there. After a change to the model, export writes Sheetwrite's model instead, with its relationships and DAX measures. It writes each table that Power Query loads only into the model back with the rows Excel stored, and reports each other table only Excel's model held as `model-loss`. Its connections part is written again too, when all its connections belong to the model, and a PivotTable over the model that Sheetwrite wrote reopens as the Sheetwrite pivot it came from. If the file gets no data model at all, the model's connections and Excel's own pivots over it are left out too, with a warning, because Excel refuses a file whose connections name a missing model. See [XLSX files](/docs/features/analysis/data-model/#xlsx-files) for what export writes and when it keeps the model in Sheetwrite metadata only.

## Edits, undo and snapshots

A `SheetwriteStore`, or a `Grid` over one, drops a graph when an invalidating edit commits. It adds no per-cell cost. Undo cannot restore the graph because the original package is not retained.

A directly passed `WorkbookSnapshot` has no edit history. The backend compares each sheet's source values against the 64-bit fingerprint that `fromXlsxWorkbook` or `fromXlsxWorkbookFile` took. This reads all cells once, O(cells), and a difference drops the dependent graph. A file opened with the grid's File > Open gets no fingerprint of its values, so a snapshot of it that you export without its store loses kept charts and pivot tables, with a warning. Export the store or the grid instead.

A store that loads a saved document trusts its kept parts, because the store that saved it had already dropped the stale ones. If you change cells in a saved document outside a store, remove `workbook.xlsxSource` from it, or a kept chart can show its old values in Excel.

Import, and loading a snapshot into a store, check each part's CRC and size by decompressing it in small chunks that are then discarded. The result of the check is remembered for each part in memory and never saved. Direct external snapshots are checked on save. Corrupt payloads drop their graphs with warnings.

`xlsxSource` objects are frozen and shared between snapshots from one store. Clone them before changing them.

## See also

- [XLSX import](/docs/import-export/xlsx-import/)
- [XLSX export](/docs/import-export/xlsx-export/)
- [LibreOffice comparison limits](/docs/import-export/libreoffice-compatibility/#what-the-comparison-proves)
- [Resource limits](/docs/import-export/large-files-and-streaming/#resource-limits)
