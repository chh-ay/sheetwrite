---
title: Grid options and presentation
description: Configure a grid with GridOptions and choose spreadsheet or data-grid headers.
menu: Options and presentation
order: 10
icon: sliders
---

`createGrid(host, options)` takes the `GridOptions` fields, and four more for the [start](#start-options).

```ts prelude="core" partial="requires the host, People workbook and data in Full setup" title="Use semantic headers"
const grid = await createGrid(host, {
  workbook,
  data,
  presentation: "data-grid",
  overscan: 4,
});
```

<div class="sw-grid-result" data-caption="Result: Ada and Grace are the first two data rows. The live data-grid header band reads Customer name and Account status instead of A and B.">

| Ada | Active |
| --- | --- |
| Grace | Paused |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="A data grid with semantic headers"
import { createGrid, type ColumnarData, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "people",
  sheets: [
    {
      id: "people",
      name: "People",
      rowCount: 2,
      columns: [
        { key: "name", header: "Customer name", width: 220 },
        { key: "status", header: "Account status", width: 160 },
      ],
    },
  ],
};
const data: ColumnarData = {
  rowCount: 2,
  columns: { name: ["Ada", "Grace"], status: ["Active", "Paused"] },
};

const grid = await createGrid(host, { workbook, data, presentation: "data-grid", overscan: 4 });
console.log(grid.store.getCell({ sheet: "people", row: 0, col: 0 }).resolved); // "Ada"
```

</details>

The header band shows "Customer name" and "Account status" instead of `A` and `B`. Row 0 still holds the first data row.

## GridOptions

```ts prelude="core" partial="requires surrounding host state" title="createGrid signature"
import type { CreateGridOptions, Grid } from "@sheetwrite/core";

type CreateGrid = (host: HTMLElement, options: CreateGridOptions) => Promise<Grid>;
```

| Field | Type | Default | Notes |
| --- | --- | --- | --- |
| `workbook` | `Workbook` | — (required) | Sheets, columns, row counts, and the `activeSheet` id. |
| `presentation` | `"spreadsheet" \| "data-grid"` | `"spreadsheet"` | Positional A/B/C headers or semantic `Column.header` labels. Addressing and data rows are unchanged. |
| `data` | `ColumnarData` | `undefined` | Eager, in-memory, column-major values. Pass this **or** `datasource`. |
| `datasource` | `DataSource` | `undefined` | Lazy, paged async source; rows fetched per visible window. See [Datasources](/docs/features/data/datasources/). |
| `datasourceStorage` | `DataSourceStorageOptions` | `{ mode: "dense" }` | Use `{ mode: "paged", chunkRows?, cacheBytes? }` for allocation-lazy datasource storage. |
| `renderer` | `"canvas" \| "worker"` | `"canvas"` | `"worker"` paints off-thread via OffscreenCanvas, falling back to canvas. See [Worker rendering](/docs/features/worker-rendering/). |
| `workerUrl` | `string \| URL` | `undefined` | Usually not needed: bundlers such as Vite build the default worker. Without a bundler, pass a browser-fetchable module URL, for example `"/sheetwrite/worker.js"` after you copy the package `dist/`. See [Worker rendering](/docs/features/worker-rendering/). |
| `theme` | `Partial<Theme>` | `undefined` | Overrides merged over `DEFAULT_THEME` and any `--sheetwrite-*` CSS vars. See [Styling](/docs/features/formatting/styles/). |
| `readOnly` | `boolean` | `false` | When `true`, users cannot edit, clear, fill, paste or format cells, and the grid's element gets `aria-readonly="true"`. |
| `hyperlinkActivation` | `"open" \| "event-only" \| "internal-navigation" \| "disabled"` | `"open"` | What following a link does, after `hyperlink-activate`, whose `preventDefault()` stops it. `open` opens an `http:`, `https:` or `mailto:` link in a new tab with `noopener,noreferrer` and goes to a link into the workbook, as Excel does; `internal-navigation` only goes to links into the workbook; `event-only` only emits the event; `disabled` rejects every activation. |
| `protectionResolver` | `ProtectionResolver` | `undefined` | Your callback that decides whether a local edit to a protected range is allowed; without one, it is refused. It runs in the browser only and is never server authorization. |
| `mutationPolicy` | `"atomic" \| "partial"` | `"atomic"` | Reject the whole local transaction on a denied protected operation, or apply allowed operations and report denied ones. |
| `transactionResourceLimits` | `Partial<TransactionResourceLimits>` | `undefined` | Overrides the inclusive operation-count and encoded-byte ceilings for every atomic mutation. |
| `renderers` | `Record<string, CellRenderer>` | `{}` | Custom cell renderers registered up front; reference one by name via `Column.renderer`. See [Custom cell renderers](#custom-cell-renderers). |
| `editors` | `Record<string, CellEditor>` | `{}` | Your own cell editors, registered up front; reference one by name via `Column.editor`. See [Custom editors](/docs/features/grid/custom-editors/). |
| `overscan` | `number` | `6` | Row and visible-column positions painted on each viewport edge; `0` disables the buffer. |
| `minColumns` | `number` | workbook width | Minimum rendered/store column count. A spreadsheet also adds empty columns to fill the element's width; a `data-grid` shows only its own columns unless you set `minColumns`. |
| `config` | `GridConfig` | `undefined` | Presence opts into the built-in toolbar. Omit it for no toolbar. See [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/). |
| `addons` | `SheetwriteAddonSettings` | `undefined` | Settings for this grid's add-ons, keyed by add-on name. Install the add-ons with `engine: { addons }`, or with `initSheetwrite({ addons })` before a component mounts; a name that is not installed rejects. |

### Start options

`CreateGridOptions` adds what a start needs:

| Field | Type | Notes |
| --- | --- | --- |
| `engine` | `GridEngineOptions` | `{ source, preload, addons }`: where the engine is, the [engine families](/docs/start/engine-families/#load-families-up-front) to load before the grid shows, and the add-ons of the page. Only the first grid of a page starts them. |
| `signal` | `AbortSignal` | Gives up a start, for example when the view goes away. The element is as before at once, and the promise rejects with the signal's reason. See [Clean up](/docs/frameworks/vanilla/#clean-up). |
| `snapshot` | `object` | A saved document, in place of `workbook` and `data`. See [Persistence](/docs/features/data/persistence/). |
| `snapshotResourceLimits` | `Partial<SnapshotResourceLimits>` | Limits for reading that document. |

## Spreadsheet and data-grid presentation

`presentation: "spreadsheet"` is the default, and grids from earlier releases keep it. It paints and announces positional column headers (`A`, `B`, `C`, …). Use `presentation: "data-grid"` when the columns describe row-object fields:

```ts prelude="core" partial="requires surrounding host state" title="Semantic data-grid headers"
const workbook: Workbook = {
  activeSheet: "people",
  sheets: [{
    id: "people",
    name: "People",
    rowCount: people.length,
    columns: [
      { key: "name", header: "Customer name", width: 220 },
      { key: "status", header: "Account status", width: 160 },
    ],
  }],
};

const grid = await createGrid(host, {
  workbook,
  data,
  presentation: "data-grid",
});
```

The semantic header occupies the same header band as `A/B/C`; it does **not** consume row 0. These keep their zero-based data coordinates:

- cell addresses, formulas, selections and row numbers
- clipboard payloads and CSV/XLSX schema labels
- mutation events and datasource ranges

Table exports use `Column.header` in both presentation modes. The data-first `Sheetwrite` components select `"data-grid"` automatically because every `SimpleColumn` requires a `title`.

## Right-to-left sheets

**Page Layout › Sheet Right-to-Left** shows the active sheet right to left, as Excel's command does, and turns it back. Your code runs it with `grid.actions.sheetRightToLeft()`; its command state is `sheetRightToLeft`, active on a right-to-left sheet. It sets `Sheet.rightToLeft`, which XLSX import reads from `<sheetView rightToLeft="1">` and export writes back. Like the sheet's zoom it is view state: it takes no undo step, and other sheets keep their own direction.

On a right-to-left sheet, as Microsoft's [Advanced options](https://support.microsoft.com/en-us/excel/advanced-options) describe:

- Column A is at the right edge and the columns run to the left. The row numbers are on the right and the vertical scroll bar on the left; the horizontal scroll bar starts at the right.
- Frozen columns stay at the right edge. The selection, the fill handle (at a cell's lower left), the note mark (at a cell's upper left), the filter buttons and the list arrow of a validation rule (at a cell's left), charts, notes and the cell editor all follow the mirrored cells.
- Right Arrow moves the active cell one column to the left on screen and Left Arrow one to the right, with Shift, Ctrl/Cmd and End mode too. Tab still moves to the next column, which is on the left.
- Text, charts and [custom cell renderers](#custom-cell-renderers) are not mirrored: each cell's content draws as it does on any sheet.
- General alignment puts numbers and dates at the right of the cell and aligns text by its own direction, as on any sheet; an explicit Align Left or Align Right keeps its side. See [Fonts and alignment](/docs/features/formatting/fonts-and-alignment/#font-and-alignment-fields).

Excel's 2003 help, [About differences between right-to-left and left-to-right worksheets](https://documentation.help/MS-Office-Excel-2003/xlconbidiAboutDifferencesRTLAndLTRSheets.htm), lists the same layout. Where a General number sits, where Align Left puts text and which way the arrow keys move are an [Excel check](https://github.com/chh-ay/sheetwrite/blob/develop/docs/contributing/excel-checks/sheet-right-to-left.md).

## Custom cell renderers

A `CellRenderer` paints or retains a DOM node for each cell in the rendered window. Register it in `renderers` or later with `grid.defineCellRenderer(name, renderer)`. When `dom` is present, it owns the cell content. The canvas still paints the cell background, border, headers, and grid lines.

```ts prelude="core" partial="requires surrounding host state" title="CellRenderer contract"
interface CellRenderer {
  canvas?(ctx: CanvasRenderingContext2D, c: CellPaintContext): void;
  dom?(c: CellPaintContext): HTMLElement;
  update?(element: HTMLElement, c: CellPaintContext): void;
  destroy?(element: HTMLElement): void;
}
```

| Hook | When it runs |
| --- | --- |
| `dom` | Creates an element when a cell enters the bounded rendered window. |
| `update` | Receives that same element after values, styles, theme, zoom, size, or scroll geometry change. Implement it to preserve focus and element-local state. |
| `destroy` | Runs immediately before the element leaves the window, is replaced by a newly registered renderer, or its grid is reset or destroyed. |

A legacy renderer with only `dom` is recreated when its value, style, theme, or size changes, but not for a pure scroll.

DOM cells are clipped to the viewport and frozen pane that owns them. A merged range produces one node for its anchor, not one node per covered cell. Plain renderer output stays hidden from assistive technology because the compact ARIA mirror already exposes its cell value. To make a renderer explicitly interactive:

1. Return a native control, or add a non-negative `tabindex`.
2. Give it an accessible name.
3. Set `element.style.pointerEvents = "auto"`.

Keyboard events from that control stay with the control instead of moving the grid.

With `renderer: "worker"`, `canvas` hooks cannot cross the Worker boundary. `dom`, `update`, and `destroy` still run on the main thread in the retained overlay.

## Framework adapters

Framework adapters classify every `GridOptions` field centrally:

| Fields | Effect of a change |
| --- | --- |
| `workbook`, `data`, `datasource`, `datasourceStorage`, `presentation`, `editors`, `protectionResolver`, `mutationPolicy`, `transactionResourceLimits` | `input-reset`: the adapter replaces the grid. |
| `renderer`, `workerUrl`, `renderers` | `renderer-reset`: the adapter replaces the grid. |
| `theme`, `readOnly`, `config`, `overscan`, `minColumns` | Live update of the existing grid. |

Readiness includes the resulting generation (a counter of how many times the adapter has created a grid) and the reason for the last reset. See [Framework lifecycle](/docs/frameworks/lifecycle/).

Framework adapters also accept `wasmSource`. Initialization happens once per page, and the first source to start it wins:

- Concurrent calls that use the same source share one attempt. A different source rejects until that attempt settles.
- If the winning attempt succeeds, every still-mounted adapter becomes ready, even when its prop changed during the attempt.
- A change to `wasmSource` after readiness warns and keeps the live grid, selection, edits, generation, and ready-event count unchanged.
- A true initialization failure remains observable through `onInitializationError`, and a later source can retry it.

## Edge cases and limits

- Presentation is construction-bound. Changing it through a framework adapter replaces the grid with `reason: "input-reset"`; it does not rename columns or move data in place.
- Pass `data` or `datasource`, not both.
- `readOnly` keeps navigation and selection. Only mutating interactions stop.
- `protectionResolver` is client-side UX policy. Your server must still authorize every submitted operation.

## See also

- [Custom editors](/docs/features/grid/custom-editors/)
- [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/)
- [Grid methods](/docs/features/grid/grid-methods/)
- [Framework lifecycle](/docs/frameworks/lifecycle/)
- API reference: [`GridOptions`](/docs/api/core/grid-options/) and [`CellRenderer`](/docs/api/core/cell-renderer/)
