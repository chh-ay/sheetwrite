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
- **Field Settings…** of a row or column field in the panel sets its sort
  order, and that of a filter picks the values it shows. **Value Field
  Settings…** of a value field opens Excel's dialog; see
  [The PivotTable Analyze and Design tabs](#the-pivottable-analyze-and-design-tabs).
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

## Right-click, double-click and type in a pivot

A pivot's output is read-only, so the grid gives its cells Excel's PivotTable
commands instead of the cell commands
([Overview of PivotTables and PivotCharts](https://support.microsoft.com/en-us/excel/overview-of-pivottables-and-pivotcharts)):

- **Right-click** a pivot cell for the PivotTable menu: **Copy**, **Format
  Cells…**, **Number Format…** (on a value), **Refresh**, then on an item's
  label **Sort**, **Filter** (**Clear Filter From "Field"**, **Keep Only
  Selected Items**, **Hide Selected Items**), **Expand/Collapse**,
  **Subtotal "Field"**, **Group…** and **Ungroup…**, and **Move**;
  **Remove "Field"**; on a value **Sort** (**Sort Smallest to Largest**,
  **Sort Largest to Smallest**, **More Sort Options…**), **Summarize Values
  By** and **Show Details**; **Field Settings…** or **Value Field
  Settings…**; and **Show Field List** or **Hide Field List**. Insert,
  Delete and Clear Contents are not offered. A read-only grid offers
  **Copy** only.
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

## The PivotTable Analyze and Design tabs

While the active cell is in a pivot, the ribbon shows Excel's contextual
**PivotTable Analyze** and **Design** tabs. Each command is one undo step
([Design the layout and format of a PivotTable](https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80)).

- **Analyze › Field Settings**, or a double-click on a caption, opens
  **Value Field Settings** for a value field and **Field Settings** for a row
  or column field.
- **Value Field Settings** sets the **Custom Name**; **Summarize Values By**
  (Sum, Count, Average, Max, Min, Product, Count Numbers, StdDev, StdDevp,
  Var, Varp); **Show Values As**, with the **Base field** and **Base item**
  that a calculation such as **% Of** or **Difference From** needs; and the
  **Number Format**.
- **Field Settings** sets the **Custom Name**, refusing another field's name
  as Excel does; **Subtotals** (**Automatic** or **None**); and on **Layout &
  Print**, outline form (with or without compact form, subtotals at the top
  of each group or the bottom) or tabular form, **Repeat item labels**,
  **Insert blank line after each item label** and **Insert page break after
  each item**. These settings override the pivot-wide ones for that field.
- **Analyze › Options** opens **PivotTable Options**: the name; on **Layout
  & Format**, the compact form indent, **For error values show**, **For
  empty cells show**, **Autofit column widths on update** and **Preserve
  cell formatting on update**; the grand totals; **Display field captions
  and filter drop downs**; and **Enable show details**.
- **Analyze › Field Headers** shows or hides the **Row Labels** and field
  captions over the labels.
- **Design › Subtotals**, **Grand Totals**, **Report Layout** (compact,
  outline or tabular form; **Repeat All Item Labels** or **Do Not Repeat
  Item Labels**) and **Blank Rows** apply to every field, replacing what
  Field Settings set for single fields, as in Excel.
- **Analyze › Group Selection**, or **Group…** in the menu of an item,
  groups as Excel does
  ([Group or ungroup data in a PivotTable](https://support.microsoft.com/en-us/office/group-or-ungroup-data-in-a-pivottable-c9d1ddd0-6580-47d1-82bc-c84a5a340725)):
  the selected items of a text field become **Group1** of a new grouped
  field named after the field (**Region2**), just outside it; a date or
  number field opens the **Grouping** dialog, as **Group Field** does.
  **Grouping** takes **Starting at** and **Ending at** (each **Auto**, the
  field's first and last value, until you clear the box), and **By**: for
  numbers the width of each range, for dates one or more of **Seconds**,
  **Minutes**, **Hours**, **Days**, **Months**, **Quarters** and **Years**,
  each a field of its own, largest first, with a **Number of days** when
  Days is the only one. **Ungroup** gives a date or number field back, and
  removes a Group Selection's group, or the grouped field with its last one.
- **Analyze › Fields, Items, & Sets › Calculated Field…** opens **Insert
  Calculated Field**: a **Name**, a **Formula** over other fields' sums,
  and the **Fields** list, whose **Insert Field** puts a field's name in
  the formula. **Add** adds the field to the values as **Sum of** it;
  **Modify** changes an existing one's formula; **Delete** removes it. Each
  is one undo step
  ([Calculate values in a PivotTable](https://support.microsoft.com/en-us/office/calculate-values-in-a-pivottable-11f41417-da80-435c-a5c6-b0185e59da77)).
- **More Sort Options…** in an item's or a value's **Sort** menu opens the
  **Sort (Field)** dialog: **Manual**, or **Ascending** or **Descending** by
  the field's labels or a value field. **Sort Smallest to Largest** on a
  value cell sorts the row field by that column's values
  ([Sort data in a PivotTable](https://support.microsoft.com/en-us/office/sort-data-in-a-pivottable-or-pivotchart-e41f7107-b92d-44ef-861f-24430830450a)).

## Styles

The PivotTable Fields panel needs `@sheetwrite/core/styles/panels.css`, and the pivot dialogs `@sheetwrite/core/styles/pivot-dialogs.css`. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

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
