---
title: Pivot tables
description: "Summarize a range or table into a pivot table with rows, columns, values and filters, edit it from the field list, and keep it through undo and sync."
---

A pivot table summarizes a range or table by the fields you choose, as Excel's PivotTable does. Users change it from the PivotTable Fields panel, and it updates when its source cells change.

```ts prelude="core" partial="requires a grid with Month, Region and Revenue columns" title="Revenue by month and region"
grid.setPivot({
  id: "revenue",
  name: "Revenue",
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 4, col: 2 } } },
  anchor: { row: 0, col: 0 },
  rows: [0], // Month
  columns: [1], // Region
  values: [{ field: 2, aggregation: "SUM" }], // Revenue
}, "summary");
```

<div class="sw-grid-result" data-caption="The pivot on the summary sheet: months down, regions across, with totals and Excel's Row Labels and Column Labels buttons. Labels sort as text, so ISO months stay in order">

| Sum of Revenue | Column Labels ▾ | | |
| --- | --- | --- | --- |
| Row Labels ▾ | Americas | EMEA | Grand Total |
| 2026-01 | 120 | 80 | 200 |
| 2026-02 | 140 | 60 | 200 |
| Grand Total | 260 | 140 | 400 |

</div>

[Try it live: a pivot and a chart over two years of orders](/showcases/analysis/).

<details>
<summary>Full setup</summary>

```ts compile runnable title="A grid with a pivot of four orders"
import { createGrid, initSheetwrite, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (!host) throw new Error("Missing #grid host");
host.style.height = "320px";

// The pivot computes once the engine's pivot family loads.
await initSheetwrite();

const workbook: Workbook = {
  activeSheet: "summary",
  sheets: [
    {
      id: "orders",
      name: "Orders",
      rowCount: 5,
      columns: [
        { key: "month", header: "Month", width: 96, type: "text" },
        { key: "region", header: "Region", width: 96, type: "text" },
        { key: "revenue", header: "Revenue", width: 96, type: "number" },
      ],
    },
    {
      id: "summary",
      name: "Summary",
      rowCount: 10,
      columns: ["a", "b", "c", "d"].map((key) => ({ key, header: "", width: 96, type: "text" as const })),
    },
  ],
};
const grid = createGrid(host, { workbook });

// The first source row holds the field names.
const rows = [
  ["Month", "Region", "Revenue"],
  ["2026-01", "Americas", 120],
  ["2026-01", "EMEA", 80],
  ["2026-02", "Americas", 140],
  ["2026-02", "EMEA", 60],
];
grid.applyTransaction({
  patches: rows.flatMap((cells, row) =>
    cells.map((value, col) => ({
      op: "set" as const,
      addr: { sheet: "orders", row, col },
      value: { kind: "literal" as const, value },
    })),
  ),
});

grid.setPivot({
  id: "revenue",
  name: "Revenue",
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 4, col: 2 } } },
  anchor: { row: 0, col: 0 },
  rows: [0],
  columns: [1],
  values: [{ field: 2, aggregation: "SUM" }],
}, "summary");
```

</details>

A pivot table summarizes a source range or a workbook table into groups. The
pivot definition is part of the document. The engine's `pivot` family calculates the
output, and updates it when source cells change: an edit updates only the
groups that the edited rows belong to. `PIVOTBY` is a formula and is separate:
it does not create a pivot table.

## Insert and edit in the grid

Grids with the ribbon have **Insert › PivotTable**. Its dialog works like
Excel's Create PivotTable dialog:

- **Table/Range** starts with the data to analyze: the table that holds the
  selection, the selected range, or, with one cell selected, the current
  region around it (the block of filled cells that Ctrl+A selects). Type a
  table name or a range such as `Sheet1!$A$1:$D$20` to change it.
- **Use this workbook's Data Model** starts from the workbook's tables and
  their relationships, with the table on the many side as the base.
- **Add this data to the Data Model** makes a table source a model source, so
  the field list also offers related tables and measures. A plain range has to
  be formatted as a table first.
- **New worksheet** puts the pivot at A3 of a new sheet, to the left of the
  active sheet; **Existing worksheet** at the cell typed in **Location**. A
  location inside another pivot's output is refused with Excel's "A PivotTable
  report cannot overlap another PivotTable report."

A pivot with no fields shows Excel's box with its name and "To build a
report, choose fields from the PivotTable Field List". The PivotTable Fields
panel opens in the side panel.

The panel is laid out like Excel's PivotTable Fields pane: the source fields,
each with a checkbox, above the **Filters**, **Columns**, **Rows** and
**Values** areas. On a phone the areas stack.

- Tick a field to add it where Excel does: a number field goes to **Values**
  as a Sum, and a text, date or logical field goes to **Rows**. Untick it to
  remove it from every area. **Search** above the list filters the fields.
- A number field counts as a date when its column has the date type, or its
  cells use a date number format. It goes to **Rows**, and in **Values** it is
  counted, as in Excel.
- Drag fields into an area or between areas. On touch screens and from the
  keyboard, use the ▾ menu of a field (**Add to Report Filter**, **Add to Row
  Labels**, **Add to Column Labels**, **Add to Values**, **Field Settings…**)
  or of an area entry (**Move Up**, **Move Down**, **Move to Beginning**,
  **Move to End**, **Move to …**, **Remove Field**).
- **Field Settings…** of a row or column field sets its sort order, and that
  of a filter picks the values it shows. **Value Field Settings…** of a value
  field sets its custom name, its aggregation and the number format of its
  value cells: a category (Number, Currency, Percentage, Scientific) or a
  custom format code. A new value field shows General, as in Excel.
- Each change is one undo step. Select a cell in a pivot's output to open its
  PivotTable Fields panel again. Hosts can do the same with
  `grid.actions.showPivotFields()`.
- A pivot over a table also lists the columns of related tables. See
  [Pivots across related tables](/docs/features/analysis/data-model/#pivots-across-related-tables).
- The pivot's header shows Excel's field buttons. See [Filter and sort from the header](#filter-and-sort-from-the-header).

## Filter and sort from the header

As in Excel, the header cells of a pivot have filter buttons. A compact pivot
shows **Row Labels** and **Column Labels**; a tabular pivot shows each row and
column field's name, each with its own button. Click a button, or select its
cell and press **Alt+Down**, to open the field's dropdown. It is the AutoFilter
dropdown, with Excel's PivotTable entries
([Filter data in a PivotTable](https://support.microsoft.com/office/filter-data-in-a-pivottable-cc1ed287-3a97-4e95-b377-ec1c6f1d4d2c)):

- **Select field** chooses the field when several row or column fields share
  one compact **Row Labels** or **Column Labels** cell.
- **Sort A to Z** and **Sort Z to A** set the field's label order.
- **Clear Filter From "Field"** removes the field's filters.
- **Label Filters** (**Date Filters** on a date field) shows the items whose
  caption equals, begins with, ends with or contains a text, or each of those
  negated, or is greater or less than a value, or between two. Text
  conditions match `*` and `?` as wildcards and ignore case.
- **Value Filters** shows the items whose total of a value field passes a
  comparison, or **Top 10**: the top or bottom items, percent or sum. An item
  is ranked among the items under the same outer item, and totals count only
  the items shown, as in Excel.
- The item list, with **Search** and **(Select All)**, keeps the checked items.

A field takes one filter at a time, as in Excel: a list of items replaces a
label or value filter, and the other way round. A filtered field's button
shows the filter glyph. Each choice changes the pivot's definition, as the
field list does, so it is one undo step and synchronizes like any other edit.
A change to the filters alone tests them once per source row. When few rows
change, only those rows move; when moving them would cost more than grouping
the rows left, the pivot is grouped again from that pass. A pivot whose
filters keep fewer than a quarter of its source rows is grouped again from
the start, which costs less than the pass.

## Slicers and timelines

A slicer shows the items of one field as buttons; a timeline shows the dates
of a date field as a band of years, quarters, months or days. Each filters the
PivotTables it connects to, Excel's Report Connections, which must share a
data source ([Use slicers to filter data](https://support.microsoft.com/en-us/excel/get-started/use-slicers-to-filter-data)).
They sit over the cells of a worksheet like charts, in `sheet.slicers`:

```ts prelude="core" partial="requires a full-engine grid with the PivotTables sales and sales-by-month" title="A Region slicer over two PivotTables"
grid.setSlicer({
  kind: "slicer",
  id: "region-slicer",
  name: "Region",
  anchor: { row: 1, col: 8, offsetX: 0, offsetY: 0, width: 180, height: 240 },
  pivots: ["sales", "sales-by-month"],
  field: 0,
});
grid.setSlicerSelection("region-slicer", ["East", "West"]);
```

A slicer keeps no selection of its own. Its selection is the keep-list of its
field in `filters` of each PivotTable it filters, and a timeline's is the date
range of its field in their `dateFilters`, as an Excel slicer cache follows the
fields of its PivotTables. So a slicer shows a filter set from the
PivotTable's dropdown, and `setSlicerSelection` sets the filter on every
connected PivotTable in one undo step: the items to keep, the first and last
day for a timeline, or `null` for Clear Filter. Removing a slicer leaves the
filter on its PivotTables; a PivotTable that Report Connections disconnects
loses it.

| Key | Meaning |
|---|---|
| `kind` | `"slicer"` or `"timeline"`. |
| `id`, `name` | Unique in the workbook among slicers and timelines. `name` is Excel's slicer or timeline Name. |
| `caption`, `showHeader` | Excel's Caption and Display header. Without a caption, the header shows the field name. |
| `anchor` | Where it sits, as a chart's anchor. Row and column edits move it as they move a chart. |
| `pivots` | The PivotTables it filters, by ID, on any sheet. IDs of removed PivotTables are ignored. |
| `field` | The source field it lists. |
| `columns`, `buttonHeight`, `buttonWidth` | A slicer's columns of buttons and their size in CSS pixels. |
| `descending`, `itemsWithNoData` | A slicer's item order and how it shows items that no row has under the other filters: `"dim"` (the default), `"hide"` or `"show"`. |
| `level`, `showSelectionLabel`, `showTimeLevel`, `showScrollbar` | A timeline's periods (`"years"`, `"quarters"`, `"months"`, the default, or `"days"`) and what it shows. |
| `style` | Excel's style name, such as `SlicerStyleLight1` or `TimeSlicerStyleDark2`. |

The operations are `{ op: "setSlicer", sheet, slicer }` and
`{ op: "removeSlicer", sheet, id }`. They synchronize, undo and restore from
version history like other document operations.

## Right-click, double-click and type in a pivot

A pivot's output is read-only, so the grid gives its cells Excel's PivotTable
commands instead of the cell commands
([Overview of PivotTables and PivotCharts](https://support.microsoft.com/en-us/excel/overview-of-pivottables-and-pivotcharts)):

- **Right-click** a pivot cell for the PivotTable menu: **Copy**, **Format
  Cells…**, **Number Format…** (on a value), **Refresh**, then on an item's
  label **Sort**, **Filter** (**Clear Filter From "Field"**, **Keep Only
  Selected Items**, **Hide Selected Items**), **Expand/Collapse**,
  **Subtotal "Field"** and **Move**; **Remove "Field"**; on a value **Summarize Values By** and **Show
  Details**; **Field Settings…** or **Value Field Settings…**; and **Show
  Field List** or **Hide Field List**. Insert, Delete and Clear Contents are
  not offered. A read-only grid offers **Copy** only.
- **Double-click** a value, or choose **Show Details**, to list the source
  rows behind it on a new sheet, left of the pivot's, as a table
  ([Expand, collapse, or show details](https://support.microsoft.com/en-us/excel/expand-collapse-or-show-details-in-a-pivottable-or-pivotchart)).
  A row is listed when its items are those of the value, it passes the
  pivot's filters, and the items it falls under are shown, so a label or
  value filter leaves its rows out of a grand total's details too. A
  collapsed item's value lists every row under it. Set
  `enableShowDetails: false` on the definition (Excel's **Enable show
  details**) to turn this off. Double-click a field's or a value's caption
  for its settings, and an outer item's label to expand or collapse it. A
  double-click never opens the cell editor in a pivot.
- **Expand and collapse** an item of a field that has inner fields with the
  +/- button before its label, a double-click on the label, or
  **Expand/Collapse** in its menu: **Expand**, **Collapse**, **Expand Entire
  Field**, **Collapse Entire Field**, **Collapse to "Field"** for each outer
  field and **Expand to "Field"** for each field past the next inner one. A
  collapsed item shows one row (or column) with its totals. The choices are
  saved as the definition's `collapsed` entries. Set `showExpandButtons:
  false` (Excel's **+/- Buttons**, OOXML `showDrill`) to hide the buttons.
- **Type** over a caption or a label to rename it in place, as Excel does
  ([Rename a field or item](https://support.microsoft.com/en-us/excel/rename-a-field-or-item-in-a-pivottable-or-pivotchart)):
  a value field's caption, such as **Sum of Revenue**, takes a custom name,
  but not a source field's name; an item's label takes a name unique in its
  field (`itemNames`), and empty text gives the item its value back; an
  outline or tabular field caption renames the field; **Row Labels** and
  **Column Labels** take `rowHeaderCaption` and `columnHeaderCaption`.
  Values and totals cannot be changed.
- While entering a formula, **point** at a pivot value to insert
  `GETPIVOTDATA(...)` for it, as Excel's **Generate GetPivotData** does. Set
  `generateGetPivotData: false` in the grid's config to insert the plain cell
  reference instead.

**Refresh** keeps Excel's place in the menu, but a computed pivot is always
current: it recomputes as its source changes. On a pivot that shows output a
file saved, it replaces that output with the computed one.

## Styles

The PivotTable Fields panel needs `@sheetwrite/core/styles/panels.css`. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

## Define a pivot

A pivot belongs to the sheet that holds its anchor cell. Commit the complete
definition with `setPivot`. A second `setPivot` with the same `id` replaces the
definition. Each call is one undo entry.

For example, take four orders in A1:C5 of an Orders sheet:

| Month | Region | Revenue |
| --- | --- | ---: |
| 2026-01 | Americas | 120 |
| 2026-01 | EMEA | 80 |
| 2026-02 | Americas | 140 |
| 2026-02 | EMEA | 60 |

A pivot of this range with Month as rows (`rows: [0]`), Region as columns
(`columns: [1]`) and the sum of Revenue as values
(`values: [{ field: 2, aggregation: "SUM" }]`) writes this at its anchor:

| Sum of Revenue | Column Labels | | |
| --- | ---: | ---: | ---: |
| Row Labels | Americas | EMEA | Grand Total |
| 2026-01 | 120 | 80 | 200 |
| 2026-02 | 140 | 60 | 200 |
| Grand Total | 260 | 140 | 400 |

The header follows Excel's layout. With column fields, its first row holds
the one value field's caption in the corner and **Column Labels** (a tabular
pivot shows the column fields' names); the column items follow, one row per
column field, then a caption row when several value fields share each item.
The last header row holds **Row Labels** (a tabular pivot shows the row
fields' names). Without column fields the header is one row: **Row Labels**
and the value captions. `getPivotResult` reports the header's size as
`headerRows` and `labelCols`.

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
grid.setPivot({
  id: "sales-by-region",
  name: "Sales by region",
  // The first range row holds the field names.
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 500, col: 4 } } },
  anchor: { row: 1, col: 1 },
  rows: [0],
  columns: [1],
  values: [{ field: 4, aggregation: "SUM", name: "Total revenue" }],
  filters: [{ field: 2, values: ["Desk", "Chair"] }],
  sort: [{ axis: "rows", field: 0, descending: false }],
});

grid.removePivot("sales-by-region");
```

| Field | Meaning |
| --- | --- |
| `id` | A stable ID, unique in the workbook. |
| `source` | A range with its header row, `{ table: tableId }` for a workbook table, or `{ model: { table, fields } }` for fields from related tables (see [Data model](/docs/features/analysis/data-model/)). A table source excludes the header and totals rows. |
| `anchor` | The top-left output cell on the owning sheet. |
| `rows`, `columns` | Source field indices that group the output rows and columns, outermost first. A field can be on one axis only. |
| `values[i].numberFormat` | The Excel number-format code of the field's value cells, including subtotals and grand totals, as Excel's Value Field Settings › Number Format sets it. Absent shows General. Header rows and labels keep their own style. XLSX files keep it as the `dataField` `numFmtId`. |
| `values` | Aggregated fields: `SUM`, `COUNT`, `AVERAGE`, `MIN`, `MAX`, `COUNTA` or `DISTINCTCOUNT`. These use the `PIVOTBY` semantics. `SUM` and `AVERAGE` round the exact sum one time. `PIVOTBY` rounds after each value, so the results can be different. A pivot with a model source can also show a measure: `{ measure: id }`. A value's `name` replaces its "Sum of Field" caption; as in Excel, a name equal to a source field's name is refused with "PivotTable field name already exists." |
| `filters` | Keep-lists: a source row contributes only if its value is in the list. |
| `labelFilters` | Excel's Label Filters on row and column fields: `{ field, op, value, to? }`, where `op` is `eq`, `neq`, `beginsWith`, `notBeginsWith`, `endsWith`, `notEndsWith`, `contains`, `notContains`, `gt`, `gte`, `lt`, `lte`, `between` or `notBetween`. |
| `dateFilters` | Excel's Date Filters › Between, as a timeline sets it, on any source field: `{ field, start, end }`, where `start` and `end` are the date serials of the first and last day kept. A row's time of day does not matter; text and blanks never pass. |
| `valueFilters` | Excel's Value Filters on row and column fields: `{ field, valueField, op, value, to? }` with `op` `eq`, `neq`, `gt`, `gte`, `lt`, `lte`, `between` or `notBetween`, or Top 10: `{ field, valueField, top: "top" \| "bottom", count, by: "items" \| "percent" \| "sum" }`. `valueField` is an index into `values`. |
| `sort` | The label order of axis fields. Fields without a key sort ascending. |
| `rowTotals` | The grand-total row at the bottom. Default `true`. |
| `columnTotals` | The grand-total column at the right. Default `true`. |
| `subtotals` | Subtotal rows and columns for multi-field axes. Default `true`. |
| `layout` | `"compact"` (one label column) or `"tabular"` (one label column per row field). Default `"compact"`. |
| `style` | The PivotTable style and its Style Options: `{ name, rowHeaders, columnHeaders, bandedRows, bandedColumns }`. Default: Excel's `PivotStyleLight16` with row and column headers on and bands off. See [PivotTable style](#pivottable-style). |

A field index is an offset in the source: column `range.start.col + i`, or
table column `i`. Invalid definitions are rejected before the document
changes. Limits: 1,000 pivots in a workbook, 256 entries in each list, and
10,000 filter values in one pivot.

## Build your own field list

The side panel uses public methods, so a host can build its own field list. It
reads plain data and never reads engine structures.

- `getPivots(sheet?)` returns copies of the definitions. It does not need the
  engine.
- `getPivotFields(sheet, id)` returns the source fields as
  `{ index, header, type }`. The type is `number`, `text`, `boolean`, `mixed`
  or `blank`.
- `getPivotResult(sheet, id)` returns the output: `status`, `anchor`, `rows`,
  `cols`, `headerRows`, `labelCols` and the cell values in row-major order. The
  status is `ok`, `error` (with `error`, for example `#SPILL!`), or
  `unavailable`.

The store has the same methods. The engine's [pivot family](/docs/start/engine-families/)
calculates pivots; it loads as soon as a workbook has a pivot or a data model.
Until it arrives, the document keeps, saves, undoes and synchronizes the
definitions, the pivot's cells stay blank, `getPivotResult` reports
`unavailable` with no rows or columns, and `getPivotFields` returns an empty
list. When it arrives, the pivots compute and the grid sends a `change` event.

## Output

The output starts at the anchor and fills cells to the right and down, like a
spill. On a spreadsheet, a sheet with fewer rows or columns than the output
needs grows to fit, in the same undo step as the `setPivot`; a data grid keeps
its size. If source cells, formulas, another spill or another pivot are in the
way, the anchor shows `#SPILL!`. The pivot appears when the blocking cells are
cleared. Output that would cover its own source also shows `#SPILL!`.

Output cells are read-only. A local edit that writes a value into them is
rejected with a `pivot-output` mutation issue. Undo and redo are not checked:
a value that undo puts back blocks the pivot, and the anchor shows `#SPILL!`.

### PivotTable style

Every pivot draws in Excel's default PivotTable style, `PivotStyleLight16`, so it stands out from the cells around it ([Design the layout and format of a PivotTable](https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80)):

- The header rows have a light Accent 1 fill, bold text and a line under them.
- Subtotal rows are bold. The Grand Total row has the header fill, bold text and a line over it; the Grand Total column is bold.
- In compact layout each row field's labels sit one indent level further in than the field before, Excel's default "Indent row labels when in compact form" of one character.

The colours are Excel's tints of Office Accent 1, mixed toward the grid's background, so they read in a light and a dark theme. They draw under the cells' own formats: a fill, border or bold that a cell sets wins. A dashboard's pivot view draws the same style. The style needs the full engine, which knows the header rows and totals; the default engine shows a file's saved output plain.

`style` holds the style name and the PivotTable Style Options. `rowHeaders: false` turns off the bold subtotal rows, `columnHeaders: false` the header fill, and `bandedRows` or `bandedColumns` tint every other data row or value column. A style without a `name` is Excel's None: the pivot draws plain, with the compact indent only. The grid draws every other name, such as a style from an imported file, in the default style's look and keeps the name; the full style gallery is not available yet.

XLSX files keep the style as the pivot's `pivotTableStyleInfo`: its `name` and the `showRowHeaders`, `showColHeaders`, `showRowStripes` and `showColStripes` options.

## Row and column edits

Edits keep pivots up to date, with the same rules as formula references:

- Rows or columns inserted or deleted around the source move or resize it.
  Inside a range source, a deleted column removes its field from the pivot,
  and the other field indices move with their columns.
- When the whole source disappears (every source row or column is deleted, or
  the source sheet or table is removed), the pivot is kept. Its source gets
  `invalid: true` and keeps the old reference. The anchor shows `#REF!`.
- When the row or column of the anchor is deleted, the pivot is kept. The
  anchor moves to the first remaining row or column at the deleted position.
- If a structural edit moves two anchors to the same cell, both definitions
  remain saved and both results report `#SPILL!`. Moving one anchor away lets
  the engine retry. An explicit local `setPivot` cannot choose an occupied
  anchor.

Undo restores the exact definition from before the edit.

### Differences from Excel

Row and column deletes treat pivots differently from Excel:

- Excel refuses a delete that cuts through part of a PivotTable. Sheetwrite
  accepts it and draws the output again at the new position.
- Excel removes a PivotTable when whole rows or columns that cover it are
  deleted. Sheetwrite keeps the pivot and moves its anchor.

The header dropdowns differ too:

- Sheetwrite has no outline layout, so field buttons are those of the compact
  and tabular layouts.
- **Date Filters** offers Equals, Before, After and Between, not Excel's
  periods such as This Month or Next Quarter.
- A value filter is calculated again from the source on every edit of the
  source, where other pivots update only the groups of the edited rows.

In-grid editing differs in two places:

- Typing the name of another item of the same field over a label is
  refused. Excel moves that item to the label's place instead.
- **Expand** on an item of the innermost field is unavailable. Excel opens
  **Show Detail** there to add an inner field.

## Snapshots and collaboration

Definitions are in `sheet.pivots` of the workbook snapshot. Snapshot
validation checks pivot references after it reads all sheets and tables, so a
pivot can refer to a sheet that comes later in the snapshot. A reference to a
missing sheet or table is an error unless the source is `invalid`.

The operations are `{ op: "setPivot", sheet, pivot }` and
`{ op: "removePivot", sheet, id }`. They synchronize like other document
operations. Two pending changes to the same pivot ID conflict during rebase.
`releaseEngineMemory` keeps the definitions and installs them in the new
engine.

## XLSX saves

Represented pivots remain pivot definitions when an imported workbook is edited
and saved. Supported definitions are written as native XLSX pivot tables and
caches. Definitions that cannot be written natively are preserved in Sheetwrite
metadata, with a warning. Export also writes their current output as cells with
its number formats, so Excel shows the values but does not recalculate them.

Show Values As is written as Excel writes it: the data field's `showDataAs`
with its base field and base item, Excel 2010's calculations (% of Parent Row,
Column or Total, % Running Total In and the ranks) in an `x14:dataField`, and
for a share without its own format the built-in `0.00%` format. Grouped fields
are the cache's `fieldGroup`: a date or number grouping that keeps its source
field's name is that field's own grouping, as Excel's Group Field makes it, and
other groupings and Group Selections get cache fields of their own. Calculated
fields are cache fields with their `formula`, and a sort by value is the
field's `autoSortScope`. Each cache carries the x14 `pivotCacheId` that slicer
caches name.

The report layout is each pivot field's `compact`, `outline`, `subtotalTop`,
`insertBlankRow` and `insertPageBreak`. Blank Rows sets `insertBlankRow` on
every row field. Repeat All Item Labels is Excel 2010's
`fillDownLabelsDefault`, and a field's own Repeat item labels its
`fillDownLabels`.

The reader captures Excel's rendered pivot values in `pivot.savedOutput` and
removes them from ordinary source cells. No engine shows those values: the
pivot family calculates fresh output. Snapshots and collaboration carry the
saved output, and XLSX export writes it back when no fresh rendered values
replace it. `setPivot` removes saved output because it no longer matches the
changed definition.

Unsupported or opaque imported pivots are different: their original parts are
preserved only while the workbook is unchanged. Editing the workbook drops those
opaque parts under the [XLSX preservation policy](/docs/import-export/kept-parts-and-round-trips/), with a warning. This does
not drop represented pivot definitions.
