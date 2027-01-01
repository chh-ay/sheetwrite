---
title: Data operations
description: Sort, filter, hide, group and aggregate rows, then set frozen panes and zoom.
order: 10
icon: sort
---

```ts prelude="core" partial="requires an initialized grid with Customer and Total columns" title="Show highest totals first"
grid.sortBy(1, false);
const total = grid.aggregate(1, "sum");
console.log(total); // 195 for Ada: 120 and Lin: 75
```

<div class="sw-grid-result" data-caption="Descending Total: the rows move, as in Excel">

| Ada | 120 |
| --- | --- |
| Lin | 75 |

</div>

[Try it live: sort and filter orders](/showcases/data-tools/).

<details>
<summary>Full setup</summary>

```ts compile title="Create and sort a two-row table"
import { createGrid, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (!host) throw new Error("Missing #grid host");
host.style.height = "320px";
const workbook: Workbook = {
  activeSheet: "s",
  sheets: [{ id: "s", name: "Sales", rowCount: 2, columns: [
    { key: "customer", header: "Customer", width: 140 },
    { key: "total", header: "Total", width: 100 },
  ] }],
};
const grid = await createGrid(host, {
  workbook,
  data: { rowCount: 2, columns: {
    customer: ["Lin", "Ada"], total: new Float64Array([75, 120]),
  } },
});
grid.sortBy(1, false);
console.log(grid.aggregate(1, "sum")); // 195
```

</details>

Sheetwrite can sort, filter, hide, group, aggregate, import, and export the active
sheet. An in-place sort rewrites the cells of a range. A view sorts and filters
the displayed rows and does not change the stored cells: the store keeps a list
of which data rows show, in which order, and the grid draws from that list.

## Sort cells in place

`grid.sortRange` and `store.sortRange` sort the cells of a range as Excel's
Sort does. The cells move to their new rows in one undoable transaction that
collaborators receive as one change, so formulas, charts and other sheets read
the sorted values. Use `grid.sortRange` in an app with a grid, so the sort joins
the grid's undo history.

The Sort A to Z and Sort Z to A commands (ribbon, toolbar and the column
context menu) and `grid.sortBy(col, ascending)` run Excel's quick sort: they sort
the table body that holds the focus cell, or else the selected range, or else
the current region around the focus cell (the block bounded by empty rows and
columns). A first row of text over numbers, logical values or blanks stays as a
header. Data › Custom Sort opens Excel's Sort dialog for the selection or the
current region: up to 64 sort levels, each a column and an order, with Add
Level, Delete Level and Copy Level, and "My data has headers". OK sorts the
cells as one undoable step. The engine sorts by cell values, case-insensitively
and top to bottom, so Sort On offers Cell Values only and Options… holds no
Case sensitive or Orientation choice; it holds "Sort view only" instead.

Order › Custom List… opens Excel's Custom Lists dialog: NEW LIST, the built-in
day and month lists (`Sun`, `Sunday`, `Jan`, `January`) and the user's own
lists from `config.customLists`. Type entries one per line under NEW LIST and
choose Add or OK to add a list; Delete removes one of the user's. The chosen
list joins the level's orders with its reverse. Text equal to an entry,
ignoring case, sorts in the list's order before every other value, which then
sorts as usual; the reverse order puts the entries last. In code, a sort key's
`customList` does the same, and it exports to XLSX as the sort condition's
`customList`. A change to the user's lists arrives in a `custom-lists-change`
event, for your app to store and pass back in `config.customLists`, as Excel
keeps them for every workbook.

```ts compile title="Sort a range by its third column"
import type { SheetwriteStore } from "@sheetwrite/core";

function sortByRevenue(store: SheetwriteStore) {
  return store.sortRange(
    { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 99, col: 3 } },
    [{ col: 2, ascending: false }],
    { hasHeader: true }, // the first row stays in place
  );
}
```

- Values, formulas, cell styles, notes and one-row hyperlinks move with their
  row. Row heights, hidden rows, conditional formats, validation rules and
  protected ranges keep their addresses.
- A formula in a moved row is adjusted for the move of its own row: relative
  row references without a sheet name move with the row, so a reference to the
  same row stays on that row. Absolute rows and references with a sheet name
  stay. Formulas outside the range keep their references.
- Hidden and filtered-out rows keep their place.
- Merged cells of the same size sort as whole records; other merged layouts
  reject the sort. A sort that would move only part of a spill range is
  rejected. A sort in a table must cover the table body.

## Display views

A view sort orders the displayed rows without moving any cell. It is saved
with the sheet and exports to XLSX as `sortState`. The Sort dialog's Options…
calls it "Sort view only".

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
grid.setViewSort([{ col: 4, ascending: false }]); // display largest first
grid.filterBy(3, "Tokyo"); // keep rows whose column-3 text contains "Tokyo"
grid.clearView();          // clear sort/filter state only
```

For filter buttons on a header row, as in Excel, see [AutoFilter](/docs/features/data/autofilter/).

For custom UI, use the composable primitives. All active column filters are ANDed
together, hidden rows and collapsed groups are subtracted, and the remaining rows
are sorted by the active multi-key sort.

Sort keys use Excel's sort order: numbers, then text, then `FALSE` and `TRUE`,
then errors. Text compares without case, character by character, in Excel's
documented character order, and skips apostrophes and hyphens. Errors are equal
to each other. A descending sort reverses this order, but blank cells are last
in both directions. Rows with equal keys keep their order.

Edits don't sort or filter again, as in Excel. A row you change stays where it
is, and an inserted row shows directly above the row it was inserted before.
Undoing a removed row puts it back in its place. To apply the view again, call
`reapplyFilter()`, or `setViewSort` with the same keys.

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
grid.setViewSort([
  { col: 4, ascending: false }, // primary key
  { col: 0, ascending: true },  // tie-breaker
]);

grid.setColumnFilter(3, { kind: "contains", text: "Tokyo" });
grid.setColumnFilter(2, { kind: "values", values: ["Retail", "Partner"] });
grid.setColumnFilter(5, { kind: "compare", op: "gte", value: 1000 });
// Excel's custom filter: COUNTIF-style conditions, joined by AND or OR.
grid.setColumnFilter(1, {
  kind: "custom",
  join: "or",
  conditions: [
    { op: "beginsWith", value: "North" },
    { op: "contains", value: "coast" },
  ],
});

const cities = grid.distinctValues(3, 100); // data source for a filter menu

grid.hideRows([1, 7, 9]);
grid.groupRows(10, 25);
grid.setGroupCollapsed(10, true);
```

| Method | Signature | Effect |
| --- | --- | --- |
| `sortBy` | `sortBy(col: number, ascending = true): ApplyTransactionResult` | Quick sort in place: the table body, selected range or current region around the focus cell. |
| `sortRange` | `sortRange(range, keys, { hasHeader? }): ApplyTransactionResult` | Sort the cells of a range in place by several keys. |
| `setViewSort` | `setViewSort(keys: readonly SortKey[]): ApplyTransactionResult` | Stable multi-key view sort; first key is primary. Cells keep their rows. |
| `filterBy` | `filterBy(col: number, needle: string): void` | Shorthand for a case-insensitive `contains` column filter. |
| `setColumnFilter` | `setColumnFilter(col: number, filter: ColumnFilter \| null): void` | Set or clear one column filter. |
| `getColumnFilters` | `getColumnFilters(): ReadonlyMap<number, ColumnFilter>` | Current active column filters. |
| `setAutoFilter` | `setAutoFilter(range: Range \| null): ApplyTransactionResult` | Excel's AutoFilter: the range's first row is its header, and column filters hide only the rows below it. `null` turns it off and clears the filters. |
| `reapplyFilter` | `reapplyFilter(): ApplyTransactionResult` | Filter again after edits; edits do not re-filter on their own, as in Excel. |
| `distinctValues` | `distinctValues(col: number, limit = 1000): CellScalar[]` | First-seen distinct resolved values for a column. |
| `hideRows` / `showRows` | `hideRows(rows)` / `showRows(rows?)` | Hide/show data rows independent of sort/filter state. |
| `hiddenRows` | `hiddenRows(): readonly number[]` | Currently hidden data rows. |
| `groupRows` / `ungroupRows` | `groupRows(start, end)` / `ungroupRows(start, end)` | Create/remove an inclusive data-row group. |
| `setGroupCollapsed` | `setGroupCollapsed(start, collapsed): void` | Collapse or expand the group starting at `start`. |
| `rowGroups` | `rowGroups(): readonly RowGroup[]` | Current row-group definitions. |
| `clearView` | `clearView(): void` | Clears the view sort and the filters. Hidden rows and row groups stay. It does not undo an in-place sort. |

`clearView()` deliberately does **not** unhide rows or expand row groups. This
matches spreadsheet behavior: clearing a filter removes the query, but explicit
hidden rows and collapsed groups remain a separate visibility state. Use
`showRows()` and `setGroupCollapsed(start, false)` to reverse those states.

Because a view reorders or hides rows, the features that depend on the
row-to-cell mapping change while a view is active:

- **Merged cells** are not drawn (the layout reports no merges under a view).
- **Drag-to-fill** fills the rows a filter shows, and under a sort the rows in the order they show; rows hidden by hand or by a collapsed group fill too, as in Excel. See [Resize, merge and fill](/docs/features/grid/resize-merge-and-fill/).

Call `clearView()` to remove the view sort and the filters. To see every row in
data-row order, also show hidden rows and expand row groups.

## Aggregate

`grid.aggregate(col: number, op: AggregateOp): number` reduces one column of the
active sheet's data to a number. `col` is the zero-based column index and `op`
is one of `"sum"`, `"avg"`, `"min"`, `"max"` or `"count"`.

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
const total = grid.aggregate(4, "sum");
const rows = grid.aggregate(0, "count");
```

## Frozen panes and zoom

Frozen panes freeze rows and columns, as Excel's Freeze Panes does. Frozen panes and zoom are view geometry, not data mutations:

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
grid.setFrozen(1, 1); // pin first view row and first column
grid.setFrozen(0, 0); // unfreeze

grid.setZoom(1.25);
console.log(grid.getZoom());
```

`setFrozen(rows, cols?)` pins leading view rows and columns while the body
scrolls. `setZoom(z)` clamps to `0.5`-`2` and scales painted row/column geometry
and fonts; workbook widths/heights remain in base units.

## Headless columnar queries

Use `@sheetwrite/queries` to parse CSV or JSON that your app provides and run saved step
lists in Rust. It is separate from worksheet display views and does not edit a
workbook. Importing the package loads no query WASM; the explicit load call does.

```ts compile title="Shape host-provided data in Rust"
import { loadQueryEngine } from "@sheetwrite/queries";

const engine = await loadQueryEngine();
const source = engine.parse(
  new TextEncoder().encode('[{"Total":120},{"Total":75}]'),
  { format: "json", columns: [{ id: "total", name: "Total", type: "number" }] },
);

const output = engine.execute(source, [
  { kind: "filter", predicate: { kind: "compare", column: "total", op: "gte", value: 100 } },
]);
```

The engine supports filter, select, rename, change type, join, group, and
unpivot. Joins use sorted flat row indexes; grouping folds adjacent key runs.
Typed output columns keep null and error bitsets, with separate sparse error
codes. No step runs on JavaScript row objects.

Null keys match null keys in joins and form one group, as in the
[M equality operator](https://learn.microsoft.com/en-us/powerquery-m/m-spec-operators#equality-operators),
[`Table.Join`](https://learn.microsoft.com/en-us/powerquery-m/table-join), and
[`Table.Group`](https://learn.microsoft.com/en-us/powerquery-m/table-group). A sum
of only null values is null, as in
[`List.Sum`](https://learn.microsoft.com/en-us/powerquery-m/list-sum).
Fatal failures throw `QueryError`, a `SheetwriteError` with a structured
`diagnostic`.

Your app fetches the sources and keeps the credentials. These functions accept bytes
or typed batches; they never fetch a URL. See the
[query package reference](/docs/api/queries/) for the full interface.

## Saved queries and refresh

A workbook can save queries in `workbook.queries`. Each saved query has a source,
its steps, and an optional output table. The queries add-on binds the saved
queries of each grid to your `fetchSource` callback: install
`queriesAddon({ fetchSource })` with `engine: { addons }` in `createGrid`, or,
once it is installed, give one grid its own with
`createGrid(host, { workbook, addons: { queries: { fetchSource } } })`. The query
engine loads in the background when such a grid is created; `querySessionOf(grid)`
resolves to the grid's session.

```ts compile title="Refresh saved queries through host fetch"
import { createGrid, type Grid, type Workbook } from "@sheetwrite/core";
import { queriesAddon, querySessionOf } from "@sheetwrite/queries";

declare const host: HTMLElement;
declare const workbook: Workbook;

const grid = await createGrid(host, {
  workbook,
  engine: {
    addons: [
      queriesAddon({
        // The host applies its own credentials and network policy here.
        fetchSource: async (request, { signal }) => {
          const response = await fetch(`/sources/${request.sourceId}`, { signal });
          return { kind: "bytes", bytes: new Uint8Array(await response.arrayBuffer()) };
        },
      }),
    ],
  },
});

async function refreshSales(grid: Grid) {
  const session = await querySessionOf(grid);

  session.define({
    id: "sales",
    name: "Sales",
    source: {
      kind: "csv",
      sourceId: "sales-feed",
      columns: [
        { id: "region", name: "Region", type: "text" },
        { id: "total", name: "Total", type: "number" },
      ],
    },
    steps: [{ kind: "filter", predicate: { kind: "compare", column: "total", op: "gt", value: 0 } }],
    output: { table: "sales", tableName: "Sales", anchor: { sheet: "sheet1", row: 0, col: 0 } },
  });

  return session.refresh("sales");
}

await refreshSales(grid);
```

- `define` runs the plan on zero-row inputs in the engine before it saves, so a
  missing column or a wrong type is reported as `invalid` and nothing is saved.
- `refresh` loads the query and every query it joins, then writes the output
  table in one undoable transaction. `refreshAll` writes every output table in
  one transaction, or none if any query fails.
- The output table holds the saved values. Formulas and pivots read it as an
  ordinary table. Undo and redo restore the recorded values without another
  fetch. Synced peers receive the written values and never fetch.
- A refresh is `stale` if a definition or its output table changes while the
  sources load. Growth into non-empty cells, or into another table, is
  `blocked`. In both cases nothing is written.
- Saved locators are public. A locator with a user name or password is
  rejected, and credentials stay in your callback.

### Query commands in the ribbon

In a grid with a query session, the ribbon, the compact ribbon and the toolbar
show three Data commands. `session.dispose()` or `grid.destroy()` removes them.

| Command | Ribbon place | What it does |
| --- | --- | --- |
| Get Data | Data › Get & Transform Data | Opens Queries & Connections with an empty query form. |
| Refresh All | Data › Queries & Connections | Runs `refreshAll`. Press it again while the refresh runs to cancel it. |
| Queries & Connections | Data › Queries & Connections | Lists the saved queries, to refresh, edit, rename, remove or select the output table of each. |

The panel loads as its own chunk the first time it opens. Its form saves
through `define`, so the engine checks the plan first. Each step is one line
that names columns as they are before the step:

| Step | Line |
| --- | --- |
| Filter rows | `Total >= 100`, `Region is null`, `Paid is true`, `Region contains "North"`, `not …` |
| Choose columns | `Region, Total` |
| Rename columns | `Total -> Amount` |
| Change type | `Total: number`, or `Total: number or null` to make failed conversions null |
| Merge queries | `Regions (left) on Region = Code` |
| Group by | `Region: Total = sum(Amount), Rows = countRows()` |
| Unpivot columns | `Jan, Feb -> Month, Value` |

Names with spaces or symbols go in double quotes. A read-only grid keeps the
commands; the grid rejects the write and the panel or the status line shows why.

An XLSX file can hold Power Query members that the engine cannot run. When the
file was imported with a Power Query codec, the panel lists them as read-only entries with the reason. They stay in the file
unchanged while the saved queries are not edited; after an edit, the next XLSX
save drops them (see [Power Query in XLSX](#power-query-in-xlsx)).

## Power Query in XLSX

Pass a Power Query codec to XLSX export and import to write saved queries as
Power Query M and read them back. `loadPowerQueryCodec` loads the same lazy
query artifact as the engine.

```ts compile title="Keep saved queries in an XLSX file"
import { type Grid, toXlsxWorkbook } from "@sheetwrite/core";
import { loadPowerQueryCodec } from "@sheetwrite/queries";

// XLSX export needs an add-on: start the grid with `engine: { addons: [xlsxAddon()] }`.
async function saveWithQueries(grid: Grid) {
  const powerQuery = await loadPowerQueryCodec();
  return toXlsxWorkbook(grid, {
    powerQuery,
    onWarning: (warning) => {
      if (warning.code === "query-loss") console.warn(warning.message);
    },
  });
}
```

- Export writes one `Section1` document in a DataMashup part
  ([MS-QDEFF](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-qdeff/27b1dd1e-7de8-45d9-9c84-dfcc7a802e37)).
  Each query with an output table also gets a workbook connection and a query
  table, so Excel shows the table as that query's output, and lists the query
  in Queries & Connections. The values are saved in the table cells as usual.
  When the data model uses the output table, Excel's data model loads it
  through the query; see
  [the data model in XLSX files](/docs/features/analysis/data-model/#xlsx-files).
- The M is built only from
  [documented Power Query functions](https://learn.microsoft.com/en-us/powerquery-m/power-query-m-function-reference).
  M does not promise a row order for joins and groups, so the exported M sorts
  by keys and added row positions, which gives Sheetwrite's order. Conversions
  use the `en-US` culture. A host source, and a file source whose locator is
  not an `http(s)` URL, have no M connector, so they are written as an M error
  with their source ID (`host-source` and `source-locator`). Each such
  difference is a `query-loss` warning.
- Import reads M as text with a bounded parser. It never evaluates M and
  never fetches a source. Supported members become saved queries, bound to
  their output tables by name. A member with any function, argument or option
  that a saved query cannot hold stays in the kept DataMashup part and is
  reported with a `query-loss` warning, which names the function.
- A `query-loss` warning also names an imported query that refreshes differently
  from Excel. With `number-type`, a column has a whole-number, currency or
  percentage type in the query: Excel rounds its values or reads `50%` as 0.5, and
  Sheetwrite reads them as plain numbers. With `conversion-culture`, the query
  converts a column to another type: Excel reads more forms than Sheetwrite, such
  as the text `1,234.50` as a number, where Sheetwrite gives a conversion error.
  With `attributes`, the query has a description, which a saved query does not keep.
- A query that joins a missing query, or that has a step which can't run, is
  written as an M error with the reason, so Excel shows no rows that the query
  would have removed.
- Files that Sheetwrite wrote also keep the exact definitions in the hidden
  workbook metadata, so identities and host sources come back unchanged.
- Without a codec, export writes output tables as values. A DataMashup kept
  from import is written back unchanged while `workbook.queries` is unchanged;
  otherwise it is dropped with a `query-loss` warning.

## See also

- [Editing and clipboard](/docs/features/grid/editing-and-clipboard/#clipboard-interoperability) for clipboard TSV, and [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/) for the toolbar sort control.
- [Concepts](/docs/concepts/documents-and-operations/#document-protocol-and-storage-transactions) for row/column `DocumentOp` transactions.
