---
title: Grid methods
description: "Every method of the Grid object that createGrid gives you, grouped by task: document and sheets, selection and editing, views, layout and lifecycle."
order: 140
icon: code
---

`await createGrid(…)` gives you a `Grid` object. Call its methods to read and change the document, the selection, the view and the layout.

The methods most code uses, by task. The sections below cover each task, and [Signatures](#signatures) lists every member of `Grid`.

| Task | Methods |
| --- | --- |
| [Document and sheets](#document-and-sheets) | `applyTransaction`, `insertRows`, `styleRange`, `undo`, `redo` |
| [Selection, editing and search](#selection-editing-and-search) | `setSelection`, `beginEdit`, `search`, `findNext` |
| [Views](#views-sort-filter-hide-and-group) | `sortBy`, `setViewSort`, `filterBy`, `hideRows`, `groupRows` |
| [Layout and appearance](#layout-and-appearance) | `setFrozen`, `setZoom`, `setColumnWidth`, `setTheme` |
| [Lifecycle](#lifecycle) | `on`, `refresh`, `destroy` |

```ts prelude="core" partial="requires an initialized grid with the item and cost rows described below" title="Drive the grid from code"
const sheet = grid.getActiveSheet();
grid.setSelection({ kind: "cell", addr: { sheet, row: 0, col: 1 } });
grid.setViewSort([{ col: 1, ascending: false }]); // display largest first
grid.setFrozen(1);      // pin the first view row
grid.setZoom(1.25);
console.log(grid.getZoom()); // 1.25
const off = grid.on("selection", ({ selection }) => console.log(selection));
// later
off();
```

<div class="sw-grid-result" data-caption="Result: costs are displayed largest first, with Desk at the top. The first view row is frozen and the live grid is zoomed to 125%.">

| Desk | 300 |
| --- | --- |
| Chair | 120 |
| Lamp | 40 |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Drive the grid from code in a page"
import { createGrid, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "costs",
  sheets: [{
    id: "costs",
    name: "Costs",
    rowCount: 3,
    columns: [
      { key: "item", header: "Item", width: 160 },
      { key: "cost", header: "Cost", width: 120 },
    ],
  }],
};

const grid = await createGrid(host, {
  workbook,
  data: { rowCount: 3, columns: { item: ["Lamp", "Desk", "Chair"], cost: new Float64Array([40, 300, 120]) } },
});

const sheet = grid.getActiveSheet();
grid.setSelection({ kind: "cell", addr: { sheet, row: 0, col: 1 } });
grid.setViewSort([{ col: 1, ascending: false }]); // display largest first
grid.setFrozen(1);      // pin the first view row
grid.setZoom(1.25);
console.log(grid.getZoom()); // 1.25
const off = grid.on("selection", ({ selection }) => console.log(selection));

// Tear down when the page goes away.
window.addEventListener("pagehide", () => {
  off();
  grid.destroy();
});
```

</details>

The grid shows column B sorted from largest to smallest, the first row stays in place while the body scrolls, and content is drawn at 125%.

## Signatures

Each name in the tables links to its entry in the [`Grid` API reference](/docs/api/core/grid/). This block lists every member of `Grid`, grouped by task. `docs:check` compares it with the published type, so it always matches the API:

```ts prelude="core" partial="interface listing; the API reference documents each member" signatures="@sheetwrite/core#Grid" title="Grid signatures"
interface Grid {
  // Document and sheets
  readonly store: Store;
  readonly actions: GridActions;
  applyTransaction(transaction: GridTransaction): ApplyTransactionResult;
  undo(): void;
  redo(): void;
  getActiveSheet(): SheetId;
  setActiveSheet(id: SheetId): void;
  addSheet(input: AddSheetInput): SheetLifecycleResult;
  removeSheet(id: SheetId): SheetLifecycleResult;
  renameSheet(id: SheetId, name: string): SheetLifecycleResult;
  moveSheet(id: SheetId, toIndex: number): SheetLifecycleResult;
  copySheet(id: SheetId, options?: { index?: number; name?: string }): SheetLifecycleResult;
  setSheetTabColor(id: SheetId, color: string | null): SheetLifecycleResult;
  setSheetVisibility(id: SheetId, visibility: SheetVisibility): SheetLifecycleResult;
  insertRows(at: number, count?: number): void;
  removeRows(at: number, count?: number): void;
  insertColumns(at: number, count?: number): void;
  removeColumns(at: number, count?: number): void;
  styleRange(range: Range, style: Style | null): void;
  setConditionalFormats(rules: readonly ConditionalFormatRule[]): void;
  setValidationRule(rule: DataValidationRule): ApplyTransactionResult;
  removeValidationRule(id: string): ApplyTransactionResult;
  setProtectedRange(protectedRange: ProtectedRange): ApplyTransactionResult;
  removeProtectedRange(id: string): ApplyTransactionResult;
  setProtectionResolver(resolver: ProtectionResolver | undefined, mode?: MutationPolicyMode): void;
  setNote(addr: CellAddress, text: string | null): ApplyTransactionResult;
  getNote(addr: CellAddress): string | null;
  setHyperlink(hyperlink: CellHyperlink): ApplyTransactionResult;
  removeHyperlink(id: string): ApplyTransactionResult;
  getHyperlink(addr: CellAddress): CellHyperlink | null;
  activateHyperlink(addr: CellAddress): boolean;
  getPivots(sheet?: SheetId): PivotDefinition[];
  setPivot(pivot: PivotDefinition, sheet?: SheetId): ApplyTransactionResult;
  removePivot(id: string, sheet?: SheetId): ApplyTransactionResult;
  getPivotFields(sheet: SheetId, id: string): PivotSourceField[];
  getPivotResult(sheet: SheetId, id: string): PivotResultView | null;
  getCharts(sheet?: SheetId): readonly ChartDefinition[];
  setChart(chart: ChartDefinition, sheet?: SheetId): ApplyTransactionResult;
  removeChart(id: string, sheet?: SheetId): ApplyTransactionResult;
  selectChart(id: string | null, sheet?: SheetId): void;
  getSelectedChart(): ChartRef | null;
  getPictures(sheet?: SheetId): readonly SheetPicture[];
  setPicture(picture: SheetPicture, sheet?: SheetId): ApplyTransactionResult;
  arrangePicture(id: string, to: "front" | "back", sheet?: SheetId): ApplyTransactionResult;
  editPictureAltText(id?: string): void;
  removePicture(id: string, sheet?: SheetId): ApplyTransactionResult;
  insertPicture(
    source: Blob | ArrayBuffer | Uint8Array,
    options?: InsertPictureOptions,
  ): Promise<InsertPictureResult>;
  selectPicture(id: string | null, sheet?: SheetId): void;
  getSelectedPicture(): PictureRef | null;
  getSlicers(sheet?: SheetId): readonly SheetSlicer[];
  setSlicer(slicer: SheetSlicer, sheet?: SheetId): ApplyTransactionResult;
  removeSlicer(id: string): ApplyTransactionResult;
  setSlicerSelection(
    id: string,
    selection: readonly CellScalar[] | { start: number; end: number } | null,
  ): ApplyTransactionResult;
  downloadCsv(filename: string, options?: CsvExportOptions): Promise<CsvExportReport>;
  exportXlsx(filename: string): Promise<void>;
  confirmXlsxExport(warnings: readonly XlsxWorkbookWarning[]): Promise<boolean>;
  importWorkbook(source: WorkbookSource, options?: { signal?: AbortSignal }): Promise<void>;
  exportSnapshot(): WorkbookSnapshot;
  applyRemoteOperations(operations: readonly DocumentOp[], options?: RemoteOperationOptions): ApplyTransactionResult;

  // Selection, editing and search
  getSelection(): Selection | null;
  setSelection(sel: Selection | null): void;
  summarizeSelection(signal?: AbortSignal): Promise<SelectionSummary | null>;
  scrollToCell(addr: CellAddress): void;
  goToCell(addr: CellAddress): boolean;
  getActiveSheetCell(): CellAddress | null;
  getActiveCellInput(): CellInputSnapshot | null;
  getCellInput(row: number, col: number): CellInputSnapshot | null;
  getCellText(addr: CellAddress): string;
  getCellMode(): CellMode;
  getCircularReference(): CellAddress | null;
  getCellAtPoint(clientX: number, clientY: number): CellAddress | null;
  beginEdit(row: number, col: number, initial?: string, selectAll?: boolean): void;
  dataEdge(row: number, col: number, dRow: number, dCol: number): number | null;
  canPasteVisibleRows(): boolean;
  search(query: string, opts?: SearchOptions): SearchResult;
  findNext(): SearchResult;
  findPrev(): SearchResult;
  selectMatch(index: number): SearchResult;
  clearSearch(): void;
  replaceCurrent(replacement: string): SearchResult;
  replaceAll(replacement: string): ReplaceResult;
  previewReplaceAll(replacement: string, limit?: number): ReplacePreview;
  highlightCells(ranges: readonly HighlightRange[] | null, color?: string): void;
  setPresenceOverlays(overlays: readonly PresenceOverlay[] | null): void;

  // Views: sort, filter, hide and group
  aggregate(col: number, op: AggregateOp): number;
  sortBy(col: number, ascending?: boolean): ApplyTransactionResult;
  sortRange(range: Range, keys: readonly SortKey[], options?: { hasHeader?: boolean }): ApplyTransactionResult;
  setViewSort(keys: readonly SortKey[]): ApplyTransactionResult;
  filterBy(col: number, needle: string): void;
  setColumnFilter(col: number, filter: ColumnFilter | null): void;
  getColumnFilters(): ReadonlyMap<number, ColumnFilter>;
  setAutoFilter(range: Range | null): ApplyTransactionResult;
  getAutoFilter(): AutoFilter | null;
  reapplyFilter(): ApplyTransactionResult;
  distinctValues(col: number, limit?: number): CellScalar[];
  hideRows(rows: readonly number[]): void;
  showRows(rows?: readonly number[]): void;
  hiddenRows(): readonly number[];
  getSelectedRows(sheet?: SheetId): number[];
  setSelectedRows(rows: readonly number[], sheet?: SheetId): void;
  selectAllRows(options?: { visibleOnly?: boolean }): void;
  clearRowSelection(): void;
  sheetRowOf(viewRow: number): number | null;
  viewRowOf(sheetRow: number): number | null;
  hideColumns(cols?: readonly number[]): void;
  showColumns(cols?: readonly number[]): void;
  hiddenColumns(): readonly number[];
  groupRows(start: number, end: number): void;
  ungroupRows(start: number, end: number): void;
  setGroupCollapsed(start: number, collapsed: boolean): void;
  rowGroups(): readonly RowGroup[];
  clearView(): void;

  // Layout and appearance
  setFrozen(rows: number, cols?: number): void;
  setZoom(zoom: number): void;
  getZoom(): number;
  getScrollPosition(): ScrollPosition;
  setScrollPosition(position: ScrollPosition): void;
  getViewState(): GridViewState;
  restoreViewState(state: GridViewState): void;
  setRowHeight(row: number, height: number): void;
  setColumnWidth(col: number, width: number): void;
  autoFitRows(range?: Range): void;
  autoFitColumns(cols?: readonly number[]): void;
  setOverscan(overscan?: number): void;
  setMinColumns(minColumns?: number): void;
  getTheme(): Theme;
  setTheme(theme: Partial<Theme>): void;
  replaceTheme(theme: Partial<Theme> | undefined): void;
  getEffectiveTheme(): Theme;
  defineCellRenderer(name: string, renderer: CellRenderer): void;
  rendererKind(): "canvas" | "worker";
  isLoading(): boolean;
  getLoadProblems(): readonly Problem[];

  // Chrome, commands and configuration
  setConfig(config: GridConfig | undefined): void;
  setReadOnly(readOnly: boolean): void;
  getCommandState(command: GridCommandName): GridCommandState;
  getFocusCellStyle(): PaintedStyle;
  getShortcutLabel(action: KeyboardAction): string;
  openKeyboardSettings(): void;
  openPanel(panel: GridPanel | null): void;
  notify(options: NoticeOptions): Notice;
  progress(options: ProgressOptions): ProgressTask;

  // Lifecycle and resources
  on<E extends keyof GridEvents>(evt: E, fn: (e: GridEvents[E]) => void): () => void;
  refresh(): void;
  getRuntimeResourceSnapshot(
    operation: RuntimeResourceOperation,
    phase: RuntimeResourcePhase,
    runtime?: RuntimeMemoryObservation,
  ): Promise<RuntimeResourceSnapshot>;
  trimMemory(): void;
  destroy(): void;
}
```

## Document and sheets

| Method | Purpose |
| --- | --- |
| [`store`](/docs/api/core/grid/#grid-store) | The underlying [`Store`](/docs/concepts/runtime-ownership/#the-store-contract): apply transactions, read cells, subscribe. |
| [`actions`](/docs/api/core/grid/#grid-actions) | The commands the toolbar and context menu run (`toggleBold()`, `merge()`, `undo()`, `exportCsv()`, …). Call them from your own controls. |
| [`setActiveSheet(id)`](/docs/api/core/grid/#grid-set-active-sheet) | Switch the visible sheet. |
| [`addSheet(input)`](/docs/api/core/grid/#grid-add-sheet) / `copySheet(id, options?)` / `moveSheet(id, toIndex)` / `setSheetTabColor(id, color)` | Add a sheet at a tab position (`input.index`), copy a sheet as Excel's **Move or Copy** does, move one, or color its tab (`#RRGGBB`, or `null` for no color). Each returns its result when the change is made; `sheet` in the result of `copySheet` is the copy's ID. A copy is named like `Sales (2)`; its references to its own sheet refer to the copy, and its tables get new names. |
| [`undo()`](/docs/api/core/grid/#grid-undo) / [`redo()`](/docs/api/core/grid/#grid-redo) | Undo or redo the last recorded cell edit (also bound to Ctrl/Cmd+Z, and Ctrl/Cmd+Shift+Z or Ctrl/Cmd+Y). |
| [`insertRows(at, count?)`](/docs/api/core/grid/#grid-insert-rows) / `removeRows(at, count?)` / `insertColumns(at, count?)` / `removeColumns(at, count?)` | Structural edits through undoable patches. |
| [`styleRange(range, style)`](/docs/api/core/grid/#grid-style-range) | Merge or clear (`null`) store-backed cell styles across a range. |
| [`setValidationRule(rule)`](/docs/api/core/grid/#grid-set-validation-rule) / `removeValidationRule(id)` | Add, replace, or remove a serializable range validation rule. List and checkbox rules get accessible editors. |
| [`setProtectedRange(range)`](/docs/api/core/grid/#grid-set-protected-range) / `removeProtectedRange(id)` / `setProtectionResolver(resolver, mode?)` | Define protected ranges and your own rule for which local edits they allow; pass `undefined` as the resolver to remove it. This is not server authorization. |
| [`setNote(addr, text)`](/docs/api/core/grid/#grid-set-note) / `getNote(addr)` | Set, clear (`null`), or read a serializable plain-text cell note. |
| [`downloadCsv(filename)`](/docs/api/core/grid/#grid-download-csv) / `exportXlsx(filename)` | Download the active data; both return a promise, `downloadCsv` with what it wrote. See [XLSX export → Errors and built-in actions](/docs/import-export/xlsx-export/#errors-and-built-in-actions). |
| `confirmXlsxExport(warnings)` | Before your app writes a workbook file, ask the user when `toXlsxWorkbook` reported a loss of what the opened file held; resolves `false` for Cancel. See [Export to XLSX](/docs/import-export/xlsx-export/). |

## Selection, editing and search

| Method | Purpose |
| --- | --- |
| [`getSelection()`](/docs/api/core/grid/#grid-get-selection) / `setSelection(sel)` | Read or set the current [`Selection`](/docs/features/grid/selection-and-keyboard/#selection-model) (`null` clears it). |
| [`scrollToCell(addr)`](/docs/api/core/grid/#grid-scroll-to-cell) | Scroll a cell into view. |
| [`beginEdit(row, col, initial?, selectAll?)`](/docs/api/core/grid/#grid-begin-edit) | Open the inline editor at a view cell. |
| [`dataEdge(row, col, dRow, dCol)`](/docs/api/core/grid/#grid-data-edge) | Ctrl+Arrow-style data-run jump target, or `null`; vertical movement is view-aware under sort/filter. |
| [`search(query, opts?)`](/docs/api/core/grid/#grid-search) | Find matching cells, as Excel's Find does: wildcards, formulas searched by default, and only the selection when it has more than one cell. Highlights the matches, selects the active match, emits `search`, and returns a [`SearchResult`](/docs/features/grid/search/#options-and-result). |
| [`findNext()`](/docs/api/core/grid/#grid-find-next) / `findPrev()` | Step the active match forward / backward, select it, and scroll it into view. |
| [`clearSearch()`](/docs/api/core/grid/#grid-clear-search) | Drop the current search and clear its highlights. |
| [`replaceCurrent(replacement)`](/docs/api/core/grid/#grid-replace-current) / `replaceAll(replacement)` | Replace matches through undoable transactions. Formula text is replaced too, unless the search used `lookIn: "values"`. See [Search](/docs/features/grid/search/). |
| [`highlightCells(ranges, color?)`](/docs/api/core/grid/#grid-highlight-cells) | Highlight arbitrary ranges (`null` clears); `color` overrides the theme highlight. |

## Views: sort, filter, hide and group

| Method | Purpose |
| --- | --- |
| [`aggregate(col, op)`](/docs/api/core/grid/#grid-aggregate) | Column aggregate (returns a number); see [Data operations](/docs/features/data/data-operations/#aggregate). |
| [`sortBy(col, ascending?)`](/docs/api/core/grid/#grid-sort-by) / `sortRange(range, keys, options?)` | Sort cells in place, as Excel does; see [Data operations](/docs/features/data/data-operations/#sort-cells-in-place). |
| `setViewSort(keys)` | View sort: sorts the displayed rows and does not move cells; see [Data operations](/docs/features/data/data-operations/#display-views). |
| [`filterBy(col, needle)`](/docs/api/core/grid/#grid-filter-by) / `setColumnFilter(col, filter)` / `getColumnFilters()` | Column filters that compose with sort, hidden rows, and row groups. `setColumnFilter(col, null)` removes one. |
| [`setAutoFilter(range)`](/docs/api/core/grid/#grid-set-auto-filter) / `getAutoFilter()` / `reapplyFilter()` | Excel's AutoFilter: filter buttons on the first row of a range, whose rows below are the only ones column filters hide. `setAutoFilter(null)` turns it off; `reapplyFilter()` filters again after edits. |
| [`distinctValues(col, limit?)`](/docs/api/core/grid/#grid-distinct-values) | First-seen distinct values for building filter menus. |
| [`hideRows(rows)`](/docs/api/core/grid/#grid-hide-rows) / `showRows(rows?)` / `hiddenRows()` | Explicit row visibility separate from sort/filter state. |
| [`getSelectedRows(sheet?)`](/docs/api/core/grid/#grid-get-selected-rows) / `setSelectedRows(rows, sheet?)` / `selectAllRows({ visibleOnly? })` / `clearRowSelection()` | The rows checked in the `rowSelection` column; see [Pick rows with checkboxes](/docs/features/grid/selection-and-keyboard/#pick-rows-with-checkboxes). |
| [`sheetRowOf(viewRow)`](/docs/api/core/grid/#grid-sheet-row-of) / [`viewRowOf(sheetRow)`](/docs/api/core/grid/#grid-view-row-of) | Map between displayed rows, which selections and `scrollToCell` use, and data rows, which A1 references and the row headers use. They differ under a filter, hidden rows or a view sort. Constant time. |
| [`goToCell(addr)`](/docs/api/core/grid/#grid-go-to-cell) / [`getActiveSheetCell()`](/docs/api/core/grid/#grid-get-active-sheet-cell) / [`getActiveCellInput()`](/docs/api/core/grid/#grid-get-active-cell-input) | Make a sheet cell the active cell, as Excel's Name Box and Go To do, also on a row a filter or Hide Rows hides. A hidden active cell shows no selection: `getSelection()` is null and the `selection` event's `sheetFocus` names it. The formula bar shows it; typing or F2 edits it there (a grid without a formula bar does not edit it from the keyboard); Copy, Cut and Delete act on it; Up and Down go to the nearest row that shows, and Left and Right stay on its row. |
| [`hideColumns(cols?)`](/docs/api/core/grid/#grid-hide-columns) / `showColumns(cols?)` / `hiddenColumns()` | Bulk-safe persisted column visibility; omitted arguments target the focused column for hide and every column for show. |
| [`groupRows(start, end)`](/docs/api/core/grid/#grid-group-rows) / `ungroupRows(start, end)` / `setGroupCollapsed(start, collapsed)` / `rowGroups()` | Row groups over inclusive data rows, with collapse state. |
| [`clearView()`](/docs/api/core/grid/#grid-clear-view) | Clears the view sort and the filters; hidden rows and row groups remain. It does not undo an in-place sort. |

## Layout and appearance

| Method | Purpose |
| --- | --- |
| [`setFrozen(rows, cols?)`](/docs/api/core/grid/#grid-set-frozen) | Pin leading view rows/columns while the body scrolls. See [Freeze bars](#freeze-bars). |
| [`actions.toggleSplit()`](/docs/api/core/grid-actions/#grid-actions-toggle-split) | Excel's View › Split: split the window above and left of the active cell into panes that scroll on their own, or remove the split. See [Split panes](#split-panes). |
| [`setZoom(z)`](/docs/api/core/grid/#grid-set-zoom) / `getZoom()` | Scale the active sheet's content from `0.1` to `4` (Excel's 10 % to 400 %) without mutating workbook base sizes. Each sheet keeps its own zoom, as in Excel: a sheet opens at its saved `Sheet.zoom`, and `exportSnapshot()` and an XLSX export of the grid save the zoom each sheet was set to. It is view state, so it makes no undo step and no collaborator sees it. |
| [`getScrollPosition()`](/docs/api/core/grid/#grid-get-scroll-position) / [`setScrollPosition(position)`](/docs/api/core/grid/#grid-set-scroll-position) | Read or set where the active sheet is scrolled to: the top-left cell of its scrolling pane and how far into that cell, in CSS pixels at 100 % zoom. See [View state](#view-state). |
| [`getViewState()`](/docs/api/core/grid/#grid-get-view-state) / [`restoreViewState(state)`](/docs/api/core/grid/#grid-restore-view-state) | Keep what a person sees of the workbook and give it back after a reload. See [View state](#view-state). |
| [`setRowHeight(row, h)`](/docs/api/core/grid/#grid-set-row-height) / `setColumnWidth(col, w)` | Set one row height or column width. `row` is a displayed row; the height is saved on its data row, so it stays with the row when the view changes. |
| [`autoFitRows(range?)`](/docs/api/core/grid/#grid-auto-fit-rows) / `autoFitColumns(cols?)` | Explicit, undoable geometry fitting from bulk reads; auto-fit never runs during paint. |
| [`setTheme(partial)`](/docs/api/core/grid/#grid-set-theme) | Merge a partial theme and repaint. |
| [`defineCellRenderer(name, r)`](/docs/api/core/grid/#grid-define-cell-renderer) | Register a custom renderer after construction. See [Custom cell renderers](/docs/features/grid/options-and-presentation/#custom-cell-renderers). |

### Freeze bars

A grip on the row header marks where the frozen rows end, and one on the column header where the frozen columns end; with nothing frozen they sit at the headers' edges, as in Google Sheets. Drag a grip to freeze up to the row or column nearest the pointer: a dashed line shows where the freeze lands, and a tip on the headers, clear of the cells, says what it freezes. Escape during the drag cancels it. The grip sits just past the line, on the scrolling side, so the last frozen row or column still resizes from its own side of the line, with a mouse or a finger. Each grip is a separator that Tab reaches: the arrow keys freeze one row or column more or less, Home unfreezes and End freezes as many as fit and still leave the body room to scroll. A drop or a key makes one undo step, as `setFrozen` does. The grips hide over a split, on a dashboard and in a read-only grid. A small grid in a page can do without them: `config: { toolbar: false, freezeBars: false }`. `setFrozen` and Freeze Panes still work.

### Split panes

**View › Split** divides the window into up to four panes that scroll on their own, as in Excel ([Split panes to lock rows or columns in separate worksheet areas](https://support.microsoft.com/en-us/office/split-panes-to-lock-rows-or-columns-in-separate-worksheet-areas-516a7001-b3ed-4122-a6bb-fd6d4a9d6434)). The bars go above and left of the active cell; a cell in the window's first row or column splits only the other way, and the window's top-left cell splits it into four equal panes. The panes above and below the bar share columns, and the panes left and right of it share rows.

- Drag a split bar to move it, or both where they cross. Drag it onto the headers or past the window's edge, or double-click it, to remove it. **View › Split** again removes the whole split.
- A click in a pane makes it the active pane: the active cell, the editor and the fill handle go there, and the keyboard scrolls that pane. Selections, search matches, notes and charts show in every pane that shows them, each clipped by its pane, and a press on a chart in any pane selects, moves or resizes it.
- The mouse wheel or touchpad scrolls the active pane, wherever the pointer is, as Excel does. On touch, a split shows and the bars stay where they are, as Excel's phone and tablet apps have no Split command.
- A zoom keeps each pane's first cell, and the bars move with the cells, so the top and left panes keep their rows and columns, as in Excel.
- Splitting and freezing are exclusive, as in Excel: Freeze Panes over a split freezes at the split, and **View › Split** over frozen panes only unfreezes them, leaving one pane.
- The split is view state, like the active cell: `Sheet.split` holds the bars' positions and the bottom-right pane's first cell, an XLSX export writes them as Excel's `<pane>`, and no undo step records a change.

### View state

As in Excel, each sheet keeps its own selection, scroll and zoom: switch to another sheet and back, and it shows what it showed when you left it. `getViewState()` returns all of it, with the active sheet, as plain JSON, so your app can keep it (in `localStorage`, say) and give it to `restoreViewState()` after a reload:

```ts prelude="core" partial="requires an initialized grid" title="Keep the view across reloads"
const key = "view:workbook-42";
addEventListener("pagehide", () => localStorage.setItem(key, JSON.stringify(grid.getViewState())));

// After the reload:
const saved = localStorage.getItem(key);
if (saved) grid.restoreViewState(JSON.parse(saved));
```

- Rows are sheet rows, so a sort, filter or hidden rows applied since leave the selection on the same cells. The scroll is the top-left cell of the scrolling pane (below frozen panes or a split, the trailing pane's), as Excel saves `topLeftCell`, plus how far into that cell, at 100 % zoom, so it holds at any zoom and in a right-to-left sheet.
- A saved row that is hidden now scrolls to the top of the next row that shows. Rows past the sheet's last row clamp to it, columns clamp to the grid's last column, and zoom to `0.1`–`4`.
- Sheets the workbook no longer has, or hides, are skipped; sheets the state leaves out keep their view.
- A value that is not a view state applies none of it: `restoreViewState` throws a `SheetwriteError` with code `"invalid-argument"` naming the first field that is wrong.
- Sort, filters, column widths and frozen panes are document state, saved with the workbook, not here. Like zoom, the view state makes no undo step and no collaborator sees it.

## Lifecycle

| Method | Purpose |
| --- | --- |
| [`on(evt, fn)`](/docs/api/core/grid/#grid-on) | Subscribe to an [event](/docs/reference/events/); returns an unsubscribe function. |
| [`refresh()`](/docs/api/core/grid/#grid-refresh) | Force a re-render, for example after mutating the workbook directly. Also asks the datasource again for rows it failed to load. |
| [`getRuntimeResourceSnapshot(operation, phase, runtime?)`](/docs/api/core/grid/#grid-get-runtime-resource-snapshot) | Resolves the memory each owner holds, for diagnostics. The first call waits for the engine's `memory` family, so call it from a timer or a diagnostics action, never while a user types or the grid paints. |
| [`destroy()`](/docs/api/core/grid/#grid-destroy) | Tear down listeners, DOM, and ARIA attributes. |

## Other methods

| Method | Purpose |
| --- | --- |
| [`applyTransaction(transaction)`](/docs/api/core/grid/#grid-apply-transaction) | Apply arbitrary patches as one undoable grid commit. |
| [`exportSnapshot()`](/docs/api/core/grid/#grid-export-snapshot) / [`applyRemoteOperations(operations)`](/docs/api/core/grid/#grid-apply-remote-operations) | Export the complete document, or apply already-persisted operations. See [Persistence](/docs/features/data/persistence/#serializable-documents). |
| [`getCommandState(name)`](/docs/api/core/grid/#grid-get-command-state) | Undo/redo availability and formatting active/mixed/disabled state. See [Command state for your own controls](/docs/features/grid/toolbar-and-ribbon/#command-state-for-your-own-controls). |
| [`getFocusCellStyle()`](/docs/api/core/grid/#grid-get-focus-cell-style) | Effective style of the focus cell: its own style over its column's `cellStyle`, with the column's `numberFormat` when neither sets one. |
| [`getCellAtPoint(clientX, clientY)`](/docs/api/core/grid/#grid-get-cell-at-point) | Resolve viewport coordinates to an active-sheet cell for [your own menus](/docs/features/grid/context-menu/#your-own-menu). |
| [`setConfig(config)`](/docs/api/core/grid/#grid-set-config) / [`setReadOnly(readOnly)`](/docs/api/core/grid/#grid-set-read-only) | Change the built-in toolbar, ribbon and menus, or turn editing on or off, without replacing the grid. |

## Edge cases and limits

- Undo history keeps at most 200 entries. It also drops its oldest entries once retained range snapshots pass 256 MiB, about twenty million-cell clears. The newest entry always stays undoable.
- The 256 MiB limit counts the snapshot bytes the engine reports, not total process memory. Copies of parsed formulas and the undo/redo data kept in JavaScript are bounded only by the 200-entry limit.
- Undo of a large clear restores the saved range directly from a packed engine snapshot.
- View sorts and filters do not change the document; an in-place sort (`sortBy`, `sortRange`) does. `clearView()` keeps hidden rows and row groups.

## See also

- [Grid options and presentation](/docs/features/grid/options-and-presentation/)
- [Events](/docs/reference/events/)
- [Search](/docs/features/grid/search/)
- [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/)
