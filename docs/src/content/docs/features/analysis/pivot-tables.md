---
title: Pivot tables
headTitle: Pivot tables in JavaScript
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

A pivot table summarizes a range or a workbook table into groups. The pivot's
definition is saved with the workbook. The engine calculates the pivot and
updates it when its source cells change; an edit recalculates only the groups
that the edited rows belong to. `PIVOTBY` is a formula and is separate:
it does not create a pivot table.

Each section below is one of Excel's PivotTable concepts, under Excel's name.
The grid sets most of them from Excel's menus, tabs and dialogs; the rest are
keys of the [pivot definition](#define-a-pivot), which your code sets with
`setPivot` and an XLSX file brings in.

## Install the add-on

Pivots compute and show their output in every grid, and they undo, sync and
round-trip through XLSX without any add-on. Their UI comes with the pivots
add-on, from `@sheetwrite/core/pivots`: the PivotTable Fields panel, the
PivotTable menu, the field and +/- buttons, Show Details, item names typed
over the output, GETPIVOTDATA when a formula points at the output, the pivot
dialogs, the PivotTable Analyze and Design tabs, **Insert › PivotTable**,
**Insert › Slicer** and **Timeline**, the Slicer and Timeline tabs, a
PivotChart's field buttons and the [data model](/docs/features/analysis/data-model/)'s
panels. Install it with the engine; grids created afterwards get it:

```ts compile title="Install the pivots add-on"
import { initSheetwrite } from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";

await initSheetwrite({ addons: [pivotsAddon()] });
```

Without it, a double-click on a pivot's output opens no cell editor, an entry
typed over it is refused, its cell menu holds Copy and Format Cells, and a
formula that points at it gets a plain reference. Slicers and timelines still
show, and filter when their buttons are clicked. A page without the add-on
carries none of the add-on's code.

## Create a PivotTable

Grids with the ribbon have **Insert › PivotTable**. Its dialog works like
Excel's Create PivotTable dialog
([Create a PivotTable](https://support.microsoft.com/en-us/excel/get-started/create-a-pivottable-to-analyze-worksheet-data)):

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

**Insert › Recommended PivotTables** (also on **PivotTable Analyze › Tools**)
suggests up to six layouts from the source's text, date and number columns,
each with a preview. **OK** inserts the chosen one on a new sheet, and
**Blank PivotTable** inserts an empty one.

A pivot with no fields shows Excel's box with its name and "To build a
report, choose fields from the PivotTable Field List".

## PivotTable Fields

The PivotTable Fields panel opens in the side panel. It is laid out like
Excel's PivotTable Fields pane
([Use the field list](https://support.microsoft.com/en-US/Excel/get-started/use-the-field-list-to-arrange-fields-in-a-pivottable)):
the source fields, each with a checkbox, above the **Filters**, **Columns**,
**Rows** and **Values** areas.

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
- **Defer Layout Update**, under the areas, holds your changes until you
  select **Update**, as in Excel.
- **Field Settings…** of a row or column field in the panel sets its sort
  order, and that of a filter picks the values it shows. **Value Field
  Settings…** of a value field opens Excel's dialog; see
  [Summarize Values By](#summarize-values-by).
- Each change is one undo step. Select a cell in a pivot's output to open its
  panel again. On a phone, the panel opens from **Show Field List** in the
  PivotTable menu instead, as in Excel's mobile apps. Your code can open it with
  `grid.actions.showPivotFields()`.
- A pivot over a table also lists the columns of related tables. See
  [Pivots across related tables](/docs/features/analysis/data-model/#pivots-across-related-tables).

## Summarize Values By

Each value field summarizes its source field with one of Excel's functions,
its `aggregation`
([Change the summary function](https://support.microsoft.com/en-us/excel/change-the-summary-function-or-custom-calculation-for-a-field-in-a-pivottable)):

| Excel | `aggregation` | Caption |
| --- | --- | --- |
| Sum | `SUM` | Sum of Revenue |
| Count | `COUNTA` | Count of Revenue |
| Average | `AVERAGE` | Average of Revenue |
| Max | `MAX` | Max of Revenue |
| Min | `MIN` | Min of Revenue |
| Product | `PRODUCT` | Product of Revenue |
| Count Numbers | `COUNT` | Count of Revenue |
| StdDev | `STDEV` | StdDev of Revenue |
| StdDevp | `STDEVP` | StdDevp of Revenue |
| Var | `VAR` | Var of Revenue |
| Varp | `VARP` | Varp of Revenue |
| Distinct Count | `DISTINCTCOUNT` | Distinct Count of Revenue |

Count counts the non-empty cells and Count Numbers the numbers, as in Excel.
StdDev and Var are the sample forms and StdDevp and Varp the population forms,
as the worksheet functions of the same names. Distinct Count needs a data
model in Excel; Sheetwrite offers it on every pivot. A pivot with a model
source can also show a measure.

Choose the function in **Summarize Values By** in the PivotTable menu of a
value, or in **Value Field Settings**. **Value Field Settings** opens from
**PivotTable Analyze › Field Settings**, the field list's **Value Field
Settings…**, the PivotTable menu, or a double-click on the value's caption.
It sets the field's **Custom Name**; **Summarize Values By**; **Show Values
As**, with the **Base field** and **Base item** a calculation needs (see
[Show Values As](#show-values-as)); and the **Number Format**, which opens
Format Cells at its Number tab. A new value field shows General, as in Excel.
A custom name equal to a source field's name, or to another value field's
caption, is refused with Excel's "PivotTable field name already exists."

## Show Values As

A value field can show each cell as a calculation over the other cells, as
Excel's **Show Values As** does
([Show different calculations](https://support.microsoft.com/en-us/office/show-different-calculations-in-pivottable-value-fields-014d2777-baaf-480b-a32b-98431f48bfec)).
Set it as the value field's `showValuesAs`:

| Excel | `calculation` | Reads |
| --- | --- | --- |
| % of Grand Total | `percentOfGrandTotal` | |
| % of Column Total | `percentOfColumnTotal` | |
| % of Row Total | `percentOfRowTotal` | |
| % Of | `percentOf` | a base field and a base item |
| % of Parent Row Total | `percentOfParentRowTotal` | |
| % of Parent Column Total | `percentOfParentColumnTotal` | |
| % of Parent Total | `percentOfParentTotal` | a base field |
| Difference From | `differenceFrom` | a base field and a base item |
| % Difference From | `percentDifferenceFrom` | a base field and a base item |
| Running Total In | `runningTotalIn` | a base field |
| % Running Total In | `percentRunningTotalIn` | a base field |
| Rank Smallest to Largest | `rankSmallestToLargest` | a base field |
| Rank Largest to Smallest | `rankLargestToSmallest` | a base field |
| Index | `index` | |

```ts prelude="core" partial="requires a pivot with Region on rows and Month on columns" title="Each month's revenue as a share of its region's"
grid.setPivot({
  id: "share",
  name: "Revenue share",
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 500, col: 2 } } },
  anchor: { row: 0, col: 0 },
  rows: [1],
  columns: [0],
  values: [
    {
      field: 2,
      aggregation: "SUM",
      showValuesAs: { calculation: "percentOfRowTotal" },
    },
  ],
});
```

- `baseField` is a source or grouped field. A base field on neither axis
  shows `#N/A` in every cell, as in Excel.
- `baseItem` is `{ item }`, an item of the base field as the pivot shows it,
  or Excel's `"previous"` and `"next"`.
- A share, such as % of Column Total, shows as `0.00%` unless the field has
  its own `numberFormat`, because Excel switches the format when you choose
  one.
- The ranks give tied items one rank and go on densely: 1, 1, 2.

Choose it on the **Show Values As** tab of **Value Field Settings**, which
lists the **Base field** and **Base item** choices that the calculation
needs.

## Group

Grouping puts the items of a field into larger items, as Excel's **Group
Field** and **Group Selection** do
([Group or ungroup data](https://support.microsoft.com/en-us/office/group-or-ungroup-data-in-a-pivottable-c9d1ddd0-6580-47d1-82bc-c84a5a340725)).
Each entry of `groups` adds a grouped field. Grouped field `g` is field
`PIVOT_GROUP_FIELD_BASE + g` in `rows`, `columns`, the filters, the sorts and
`baseField`, so a column added to the source renumbers no group.

- **Dates**, `{ field, dates: { by } }`: `by` is `years`, `quarters`,
  `months`, `days`, `hours`, `minutes` or `seconds`, one part for each grouped
  field, as Excel lists the parts. The items are Excel's: `2026`, `Qtr1`,
  `Jan`, `1-Jan`, `1 PM`, `:05`. `days` above 1 groups runs of that many days
  from `start`, such as `1/1/2026 - 1/7/2026`.
- **Numbers**, `{ field, numbers: { by } }`: ranges `by` wide, such as `0-9`
  and `10-19`.
- **Group Selection**, `{ field, items: [{ name, items }] }`: each named group
  holds the listed items. Other items stay themselves. The grouped field is
  named after its field, as Excel's "Region2".

`start` and `end` set Excel's **Starting at** and **Ending at**. Without them
the grouping starts at the field's first date or number and ends at its last,
Excel's Auto. Dates and numbers outside them fall in items such as
`<1/1/2026` and `>12/31/2026`. A group's `name` replaces its caption, such as
"Months (Date)".

```ts prelude="core" partial="requires a source with a Date column (0) and Revenue (2)" title="Revenue by year and quarter"
import { PIVOT_GROUP_FIELD_BASE } from "@sheetwrite/core";

grid.setPivot({
  id: "by-quarter",
  name: "Revenue by quarter",
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 500, col: 2 } } },
  anchor: { row: 0, col: 0 },
  groups: [
    { field: 0, name: "Year", dates: { by: "years" } },
    { field: 0, name: "Quarter", dates: { by: "quarters" } },
  ],
  rows: [PIVOT_GROUP_FIELD_BASE, PIVOT_GROUP_FIELD_BASE + 1],
  columns: [],
  values: [{ field: 2, aggregation: "SUM" }],
});
```

In the grid, **PivotTable Analyze › Group Selection** or **Group Field**, or
**Group…** in the PivotTable menu of an item, groups as Excel does:

- On text items, the selected items become **Group1** of a new grouped field
  named after the field (**Region2**), just outside it. Another Group
  Selection on the field adds **Group2**.
- On a date or number field, it opens the **Grouping** dialog, as **Group
  Field** does: **Starting at** and **Ending at** (each **Auto** until you
  clear the box), and **By**. For numbers, By is the width of each range.
  For dates, it is one or more of **Seconds**, **Minutes**, **Hours**,
  **Days**, **Months**, **Quarters** and **Years**, each a grouped field of
  its own, largest first, with a **Number of days** when Days is the only
  one. As in Excel, the smallest part keeps the field's name and the others
  are named **Years**, **Quarters** and so on.
- **Ungroup** gives a date or number field back in its place. On a group's
  name it removes that group, and with the last one the grouped field.

A date field that the field list puts on Rows or Columns groups as Excel's
automatic date grouping does: dates in two or more years by **Years**,
**Quarters** and **Months**, dates in two or more months of one year by
**Months** and **Days**, and dates in one month not at all. Each part is a
grouped field of its own (**Months (Date)**), above the date field, with
its items collapsed. The groups keep Auto bounds, so a refresh regroups the
new dates. `getPivotFields` reports these parts for each number field as
`automaticDateGroups`.

## Calculated fields

A calculated field is a formula over other fields, as Excel's **Calculated
Field** makes it
([Calculate values in a PivotTable](https://support.microsoft.com/en-us/excel/calculate-values-in-a-pivottable)).
Each entry of `calculatedFields` is `{ name, formula }`, and a value field
shows calculated field `c` as `PIVOT_CALCULATED_FIELD_BASE + c`:

```ts prelude="core" partial="requires a source with Revenue (2) and Cost (3)" title="A margin calculated field"
import { PIVOT_CALCULATED_FIELD_BASE } from "@sheetwrite/core";

grid.setPivot({
  id: "margin",
  name: "Margin",
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 500, col: 3 } } },
  anchor: { row: 0, col: 0 },
  rows: [1],
  columns: [],
  calculatedFields: [{ name: "Margin", formula: "=(Revenue - Cost) / Revenue" }],
  values: [{ field: PIVOT_CALCULATED_FIELD_BASE, aggregation: "SUM", numberFormat: "0.0%" }],
});
```

- The formula names source fields by their names, in quotes when they are
  not one word: `='Unit Price' * Units`.
- As in Excel, the formula reads the sum of each field in each cell, and
  totals evaluate the formula on their own sums. They do not add the cells
  above them.
- A formula that does not parse shows `#NAME?`.

In the grid, **PivotTable Analyze › Fields, Items, & Sets › Calculated
Field…** opens Excel's **Insert Calculated Field**: a **Name**, a
**Formula**, and the **Fields** list, whose **Insert Field** puts a field's
name in the formula. **Add** adds the field to the values as "Sum of" it,
**Modify** changes an existing field's formula, and **Delete** removes the
field with its value fields. Each is one undo step. A source field's name is
refused, as Excel does.

## Sort

Row and column items sort in ascending order by default: numbers, then text,
then logical values, then blanks, as in Excel
([Sort data in a PivotTable](https://support.microsoft.com/en-us/office/sort-data-in-a-pivottable-or-pivotchart-e41f7107-b92d-44ef-861f-24430830450a)).

- **Sort** in the PivotTable menu of a label, the field's header dropdown and
  **Field Settings…** in the field list set the field's order: **Sort A to
  Z** and **Sort Z to A**, or **Smallest to Largest** and **Oldest to
  Newest** for numbers and dates.
- A sort by value orders a field's items by a value field, in the grand total
  or in an item of the other axis, as Excel's **Sort Largest to Smallest** on
  a value cell does. Set it as `sort[i].byValue`: `{ value }` sorts by value
  field `value` in the grand total, and `{ value, column }` in the column
  items that `column` names, outer item first. Items without a value sort
  last. **Sort Smallest to Largest** and **Sort Largest to Smallest** in the
  PivotTable menu of a value cell set it: the row field by that cell's
  column, or in the grand total row, the column field.
- **More Sort Options…** in the **Sort** menu of an item or a value opens
  Excel's **Sort (Field)** dialog: **Manual (you can drag items to rearrange
  them)**, or **Ascending** or **Descending** by the field's labels or a value
  field.
- A manual order keeps the items where you put them. Type the name of
  another item over a label to move that item there (see
  [Move an item](#right-click-double-click-and-type-in-a-pivot)); the order is
  saved as the field's `itemOrder` in `fields`. Items that the order does not
  list follow in label order. A sort replaces the manual order, as in Excel.

## Filter

A pivot filters its data in five ways, as Excel's PivotTables do
([Filter data in a PivotTable](https://support.microsoft.com/office/filter-data-in-a-pivottable-cc1ed287-3a97-4e95-b377-ec1c6f1d4d2c)).
Each one is a key of the definition, so each choice is one undo step and
synchronizes like any other edit.

- **Report filters**: a field in the **Filters** area filters the whole
  report. A row above the report shows the field's caption and "(All)", its
  one shown item, or "(Multiple Items)", with a button that opens the field's
  dropdown. A blank row separates the filter rows from the report.
- **Item filters**: the checked items of a row or column field's list.
- **Label Filters** (**Date Filters** on a date field): the items whose
  caption equals, begins with, ends with or contains a text, or each of those
  negated, or is greater or less than a value, or between two. Text
  conditions match `*` and `?` as wildcards and ignore case.
- **Value Filters**: the items whose total of a value field passes a
  comparison, or **Top 10**: the top or bottom items, percent or sum. An item
  is ranked among the items under the same outer item, and totals count only
  the items shown, as in Excel.
- **Date ranges**: `dateFilters` keeps the source rows whose date in a field
  falls between a first and a last day, as Excel's **Date Filters ›
  Between** on a timeline does. The field need not be on an axis. **Clear
  Filter From "Field"** removes it with the field's other filters.

As in Excel, the header cells of a pivot have filter buttons. A compact pivot
shows **Row Labels** and **Column Labels**; an outline or tabular pivot shows
each row and column field's name, each with its own button. Click a button,
or select its cell and press **Alt+Down**, to open the field's dropdown: the
AutoFilter dropdown with Excel's PivotTable entries:

- **Select field** chooses the field when several row or column fields share
  one compact **Row Labels** or **Column Labels** cell.
- **Sort A to Z** and **Sort Z to A** set the field's label order.
- **Clear Filter From "Field"** removes the field's filters.
- **Label Filters** or **Date Filters**, and **Value Filters**, as above.
- The item list, with **Search** and **(Select All)**, keeps the checked items.

A field takes one filter at a time, as in Excel: a list of items replaces a
label or value filter, and the other way round. A filtered field's button
shows the filter glyph. **Keep Only Selected Items** and **Hide Selected
Items** in the PivotTable menu filter the items you select, and **PivotTable
Analyze › Clear › Clear Filters** removes every filter but keeps the fields
in place.

A change to the filters alone, such as a slicer click, tests them once per
source row instead of building the pivot again. When few rows change, only
those rows move; when moving them would cost more than grouping the rows
left, the pivot is grouped again from that pass. A pivot whose filters keep
fewer than a quarter of its source rows is grouped again from the start,
which costs less than the pass. A pivot with value filters is built again,
because the ranking reads every item.

## Report Layout

The layout of the labels follows Excel's **Design › Report Layout**
([Design the layout and format of a PivotTable](https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80)):

- **Compact form** (`layout: "compact"`, the default) puts every row field in
  one column, each inner field indented one level further, under **Row
  Labels**.
- **Outline form** (`"outline"`) gives each row field its own column and each
  item its own row.
- **Tabular form** (`"tabular"`) gives each row field its own column and
  starts an item on the row of its first inner item.
- **Repeat All Item Labels** (`repeatLabels`) shows an outer item's label on
  every row it covers, in outline and tabular form.
- **Blank Rows › Insert Blank Line after Each Item** (`blankRows`) adds a
  blank row after each outer item.
- **Subtotals** shows a subtotal for each outer item of a multi-field axis:
  `subtotals: true` shows them where the layout puts them, `"top"` in the
  item's own row, `"bottom"` after its items as "East Total", and `false`
  hides them. Tabular form always shows them at the bottom.
- **Grand Totals**: `rowTotals` is the total row at the bottom and
  `columnTotals` the total column at the right, each on by default.
- **Σ Values**: with two or more value fields, the value captions are one more
  column field, innermost by default. `valuesOnRows` moves them to the rows
  and `valuesPosition` sets their place among the axis's fields.

**Design** sets these for the whole pivot, as in Excel: **Subtotals** (**Do
Not Show Subtotals**, **Show all Subtotals at Bottom of Group** or **at Top of
Group**), the four **Grand Totals** choices, **Report Layout** (**Show in
Compact Form**, **Show in Outline Form**, **Show in Tabular Form**, **Repeat
All Item Labels**, **Do Not Repeat Item Labels**) and **Blank Rows**
(**Insert Blank Line after Each Item**, **Remove Blank Line after Each
Item**). Each one replaces what Field Settings set for single fields.

**Field Settings** of a row or column field, from **PivotTable Analyze ›
Field Settings** or a double-click on the field's caption, sets that field
alone, as `fields`: its **Custom Name** (another field's name is refused, as
in Excel); **Subtotals** **Automatic** or **None**; and on **Layout & Print**,
outline form (with or without compact form, and subtotals at the top or the
bottom of each group) or tabular form, **Repeat item labels**, **Insert blank
line after each item label** and **Insert page break after each item**. A key
that an entry sets wins over the pivot's. An entry's `itemOrder` is the
field's manual item order (see [Move an item](#right-click-double-click-and-type-in-a-pivot)).

```ts prelude="core" partial="requires a source with Region (0), Product (1) and Revenue (2)" title="Tabular form with repeated labels and a blank line after each region"
grid.setPivot({
  id: "tabular",
  name: "Revenue by region and product",
  source: { range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 500, col: 2 } } },
  anchor: { row: 0, col: 0 },
  rows: [0, 1],
  columns: [],
  values: [{ field: 2, aggregation: "SUM" }],
  layout: "tabular",
  repeatLabels: true,
  fields: [{ field: 0, name: "Sales region", blankRowAfter: true }],
});
```

**PivotTable Options** sets the report's text: "When in compact form indent
row labels" (`compactIndent`), "For error values show" (`errorText`) and "For
empty cells show" (`emptyCellText`). **PivotTable Analyze › Field Headers**
shows or hides the **Row Labels** and field captions over the labels
(`showFieldHeaders`). `rowHeaderCaption` and `columnHeaderCaption` replace
**Row Labels** and **Column Labels**, and `itemNames` gives items captions of
their own; type over a caption or a label to set them.

## PivotTable styles

Every pivot draws in Excel's default PivotTable style, `PivotStyleLight16`, so it stands out from the cells around it:

- The header rows have a light Accent 1 fill, bold text and a line under them.
- Subtotal rows are bold. The Grand Total row has the header fill, bold text and a line over it; the Grand Total column is bold.
- In compact layout each row field's labels sit one indent level further in than the field before, Excel's default "Indent row labels when in compact form" of one character.

The colours are Excel's tints of Office Accent 1, mixed toward the grid's background, so they read in a light and a dark theme. They draw under the cells' own formats: a fill, border or bold that a cell sets wins. A dashboard's pivot view draws the same style. The style needs the pivot family, which knows the header rows and totals; a file's saved output shows plain until it loads.

`style` holds the style name and the PivotTable Style Options, which **Design** sets. `rowHeaders: false` turns off the bold subtotal rows, `columnHeaders: false` the header fill, and `bandedRows` or `bandedColumns` tint every other data row or value column. A style without a `name` is Excel's None: the pivot draws plain, with the compact indent only. The grid draws every other name, such as a style from an imported file, in the default style's look and keeps the name; the full style gallery is not available yet.

The PivotTable Fields panel and the pivot dialogs need `@sheetwrite/core/styles/panels.css` and `@sheetwrite/core/styles/pivot-dialogs.css`. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

## PivotTable Analyze and Design tabs

While the active cell is in a pivot, the ribbon shows Excel's two
PivotTable tabs:

- **PivotTable Analyze** ("PivotTable" on a narrow ribbon): **PivotTable
  Name** and **Options**; **Field Settings** of the active field; **Group
  Selection**, **Ungroup** and **Group Field** (see [Group](#group));
  **Insert Slicer**, **Insert Timeline** and **Filter Connections** (see
  [Slicers and timelines](#slicers-and-timelines));
  **Refresh** and **Refresh All**, and **Change Data Source**; **Clear**
  (**Clear All**, **Clear Filters**), **Select** (**Labels and Values**,
  **Values**, **Labels**, **Entire PivotTable**) and **Move PivotTable**;
  **Fields, Items, & Sets › Calculated Field…** (see
  [Calculated fields](#calculated-fields)); **PivotChart** and **Recommended
  PivotTables**; and **Field List** and **Field Headers**.
- **Design**: **Subtotals**, **Grand Totals**, **Report Layout** and **Blank
  Rows** (see [Report Layout](#report-layout)); the PivotTable Style Options
  **Row Headers**, **Column Headers**, **Banded Rows** and **Banded Columns**;
  and the PivotTable Styles **None** and **Light 16**.

**PivotTable Options** sets the pivot's name; on **Layout & Format**, the
compact form indent, **For error values show**, **For empty cells show**,
**Autofit column widths on update** (`autofitColumns`) and **Preserve cell
formatting on update** (`preserveFormatting`); the grand totals for rows and
for columns; **Display field captions and filter drop downs**; and **Enable
show details**. **Change PivotTable Data Source** keeps the fields by name, as
Excel does. **Move PivotTable** moves the pivot to A3 of a new worksheet or to
a cell, in one undo step.

A computed pivot is always current: it updates as its source changes.
**Refresh** applies the update options, and on a pivot that shows output a
file saved, it replaces that output with the computed one. **Data › Refresh
All** also refreshes the pivots, after the workbook's queries.

## Slicers and timelines

A slicer shows the items of one field as buttons; a timeline shows the dates
of a date field as a band of years, quarters, months or days. Each filters the
PivotTables it connects to, Excel's Report Connections, which must share a
data source ([Use slicers to filter data](https://support.microsoft.com/en-us/excel/get-started/use-slicers-to-filter-data)).
They sit over the cells of a worksheet like charts, in `sheet.slicers`.

In the grid, select a PivotTable cell and choose **Insert › Slicer** or
**Insert › Timeline**, or **Insert Slicer** or **Insert Timeline** on
**PivotTable Analyze › Filter**. **Insert Slicers** lists the PivotTable's
fields to check, one slicer each; **Insert Timelines** lists its date fields.
**Filter Connections**, beside them, lists the slicers and timelines of the
PivotTable's data source and checks the ones that filter it; check or uncheck
one to connect or disconnect it. Then:

- **Click** a slicer button to keep that item alone. **Ctrl+click**, or turn
  on **Multi-Select (Alt+S)** in the header, to add or remove one item.
  **Clear Filter (Alt+C)** shows every item again.
- On a timeline, **click** a period or **drag** across several to keep that
  span, pick **Years**, **Quarters**, **Months** or **Days** in **Time
  Level**, and **Clear Filter** to keep every date.
- Items that no row has under the other filters are dimmed, as in Excel, or
  hidden or shown as they are by **Slicer Settings**.
- While a slicer or timeline is selected, the ribbon shows its contextual
  **Slicer** or **Timeline** tab: the caption, **Report Connections** (the
  PivotTables it filters), **Slicer Settings** (name, caption, **Display
  header**, item order and items with no data), the styles, and a slicer's
  **Columns** and button **Height** and **Width**, or a timeline's
  **Header**, **Selection Label**, **Scrollbar** and **Time Level**. While
  the width is automatic, **Width** shows the width the buttons are drawn at,
  as Excel's does; it stays automatic until you type one.
- Slicer buttons are at least 44 px tall on touch screens.

Your code adds them with `setSlicer`:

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

A slicer click changes only the PivotTables' filters, so each PivotTable
refilters its kept groups instead of building again; see [Filter](#filter).
A PivotChart of a filtered PivotTable redraws with it, and shows Excel's
field buttons on the chart, which open the PivotTable's field dropdowns.

XLSX files keep slicers and timelines as Excel's: a slicer or timeline over
PivotTables that import as definitions comes in as a `sheet.slicers` entry,
and export writes its cache, its view, its shape in the sheet's drawing and
its workbook name, with the cache's selection taken from the PivotTables'
filters. A slicer whose PivotTables are not written as Excel PivotTables is
kept in Sheetwrite's own data in the file, with a warning. Slicers over workbook
tables, and over PivotTables Sheetwrite keeps without reading, are kept as is; see
[Excel slicers and timelines](/docs/import-export/kept-parts-and-round-trips/#excel-slicers-and-timelines).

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
- **Show Detail**: **Expand**, or a double-click, on an item of the innermost
  field opens Excel's **Show Detail** dialog, which lists the fields on
  neither axis. The chosen field becomes the axis's innermost field, shown
  under that item only; the field's other items stay collapsed. A pivot
  without values has no detail to show.
- **Type** over a caption or a label to rename it in place, as Excel does
  ([Rename a field or item](https://support.microsoft.com/en-us/excel/rename-a-field-or-item-in-a-pivottable-or-pivotchart)):
  a value field's caption, such as **Sum of Revenue**, takes a custom name,
  but not a source field's name; an item's label takes a name (`itemNames`),
  and empty text gives the item its value back; an outline or tabular field
  caption renames the field; **Row Labels** and
  **Column Labels** take `rowHeaderCaption` and `columnHeaderCaption`.
  Values and totals cannot be changed.
- **Move an item** by typing the name of another item of the same field over
  a label, as Excel does: that item takes the label's place and the items
  between shift by one. The field's order becomes manual, saved as its
  `itemOrder` in `fields` (OOXML: the field's item order without a
  `sortType`), until a sort replaces it.
- While entering a formula, **point** at a pivot value to insert
  `GETPIVOTDATA(...)` for it, as Excel's **Generate GetPivotData** does. Set
  `generateGetPivotData: false` in the grid's config to insert the plain cell
  reference instead.

These commands read the layout the engine computed, so they work in every
report layout: compact, outline or tabular form, subtotals at the top or the
bottom, blank rows, Σ Values on rows and report filter rows.

## PivotCharts

A chart with `pivot` plots a pivot, as an Excel PivotChart does
([Create a PivotChart](https://support.microsoft.com/en-us/office/create-a-pivotchart-c1b1e057-6990-4c38-b52b-8255538e7b1c)).
Select a pivot cell and choose **PivotTable Analyze › PivotChart**, or
**Insert › Charts**: as in Excel, a chart inserted from a pivot is a
PivotChart of it. The chart plots the leaf items, one series for each value
field and column item, and never the subtotals or grand totals. It follows
the pivot's fields, filters and sort. The value axis takes the value field's
number format, `0.00%` for a share. See
[Charts over pivots](/docs/features/analysis/charts/#charts-over-pivots).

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
the one value field's caption in the corner and **Column Labels** (an outline
or tabular pivot shows the column fields' names); the column items follow, one
row per column field, then a caption row when several value fields share each
item. The last header row holds **Row Labels** (an outline or tabular pivot
shows the row fields' names). Without column fields the header is one row:
**Row Labels** and the value captions. Report filter rows and the blank row
under them come first. `getPivotResult` reports the header's size as
`headerRows`, of which `pageRows` are report filter rows, and `labelCols`.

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
| `name` | The PivotTable Name. |
| `source` | A range with its header row, `{ table: tableId }` for a workbook table, or `{ model: { table, fields } }` for fields from related tables (see [Data model](/docs/features/analysis/data-model/)). A table source excludes the header and totals rows. |
| `anchor` | The top-left output cell on the owning sheet, where the report filter rows start. |
| `rows`, `columns` | Source or grouped field indices that group the output rows and columns, outermost first. A field can be on one axis only. |
| `values` | Value fields: `{ field, aggregation, name?, numberFormat?, showValuesAs? }` (see [Summarize Values By](#summarize-values-by) and [Show Values As](#show-values-as)), or `{ measure }` on a model source. `numberFormat` is the Excel number-format code of the field's value cells, including subtotals and grand totals. `SUM` and `AVERAGE` round the exact sum one time; `PIVOTBY` rounds after each value, so the results can be different. |
| `filters` | Keep-lists: a source row contributes only if its value is in the list. A filter on a field off both axes is a report filter. |
| `labelFilters` | Label Filters: `{ field, op, value, to? }`, where `op` is `eq`, `neq`, `beginsWith`, `notBeginsWith`, `endsWith`, `notEndsWith`, `contains`, `notContains`, `gt`, `gte`, `lt`, `lte`, `between` or `notBetween`. |
| `dateFilters` | Excel's Date Filters › Between, as a timeline sets it, on any source field: `{ field, start, end }`, where `start` and `end` are the date serials of the first and last day kept. A row's time of day does not matter; text and blanks never pass. |
| `valueFilters` | Value Filters: `{ field, valueField, op, value, to? }` with `op` `eq`, `neq`, `gt`, `gte`, `lt`, `lte`, `between` or `notBetween`, or Top 10: `{ field, valueField, top: "top" \| "bottom", count, by: "items" \| "percent" \| "sum" }`. `valueField` is an index into `values`. |
| `sort` | The label order of axis fields, and `byValue` sorts (see [Sort](#sort)). Fields without a key sort ascending. |
| `groups` | Grouped fields (see [Group](#group)). |
| `calculatedFields` | Calculated fields (see [Calculated fields](#calculated-fields)). |
| `layout`, `repeatLabels`, `blankRows`, `subtotals`, `fields`, `valuesOnRows`, `valuesPosition` | The report layout (see [Report Layout](#report-layout)). |
| `rowTotals`, `columnTotals` | The grand-total row at the bottom and column at the right. Default `true`. |
| `emptyCellText`, `errorText`, `compactIndent`, `showFieldHeaders`, `rowHeaderCaption`, `columnHeaderCaption`, `itemNames` | The report's text (see [Report Layout](#report-layout)). |
| `collapsed` | Collapsed items of row and column fields. |
| `style` | The PivotTable style and its Style Options. See [PivotTable styles](#pivottable-styles). |
| `autofitColumns`, `preserveFormatting` | PivotTable Options' update options. Default `true`. |
| `enableShowDetails`, `showExpandButtons` | Show Details and the +/- buttons. Default `true`. |

A field index is an offset in the source: column `range.start.col + i`, or
table column `i`. Invalid definitions are rejected before the document
changes. Limits: 1,000 pivots in a workbook, 256 entries in each list, 256
grouped and 256 calculated fields in one pivot, and 10,000 filter values in
one pivot.

## Build your own field list

The side panel uses only public methods, so your app can build its own field
list. They return plain data.

- `getPivots(sheet?)` returns copies of the definitions. It does not need the
  engine.
- `getPivotFields(sheet, id)` returns the source fields as
  `{ index, header, type, automaticDateGroups }`. The type is `number`,
  `text`, `boolean`, `mixed` or `blank`.
- `getPivotResult(sheet, id)` returns the output: `status`, `anchor`, `rows`,
  `cols`, `headerRows`, `pageRows`, `labelCols` and the cell values in
  row-major order. The status is `ok`, `error` (with `error`, for example
  `#SPILL!`), or `unavailable`.

The store has the same methods. Pivots are calculated by a part of the engine
that [loads on demand](/docs/start/engine-families/) (the `pivot` engine family),
as soon as a workbook has a pivot or a data model.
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

## Row and column edits

Edits keep pivots up to date, with the same rules as formula references:

- Rows or columns inserted or deleted around the source move or resize it.
  Inside a range source, a deleted column removes its field and its groups
  from the pivot, and the other field indices move with their columns.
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

## Differences from Excel

Row and column deletes treat pivots differently from Excel:

- Excel refuses a delete that cuts through part of a PivotTable. Sheetwrite
  accepts it and draws the output again at the new position.
- Excel removes a PivotTable when whole rows or columns that cover it are
  deleted. Sheetwrite keeps the pivot and moves its anchor.

The header dropdowns differ too:

- **Date Filters** offers Equals, Before, After and Between, not Excel's
  periods such as This Month or Next Quarter.

A pivot keeps no items that its source no longer holds, so Excel's **Show
items with no data** is not available.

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
caches, so Excel opens them as PivotTables with every feature on this page.
Definitions that cannot be written natively, such as a Distinct Count outside
a data model, are kept in Sheetwrite's own data in the file, with a warning. Export
also writes their current output as cells with its number formats, so Excel
shows the values but does not recalculate them.

Show Values As is written as Excel writes it: the data field's `showDataAs`
with its base field and base item, Excel 2010's calculations (% of Parent Row,
Column or Total, % Running Total In and the ranks) in an `x14:dataField`, and
for a share without its own format the built-in `0.00%` format. Grouped fields
are the cache's `fieldGroup`: a date or number grouping that keeps its source
field's name is that field's own grouping, as Excel's Group Field makes it, and
other groupings and Group Selections get cache fields of their own. Calculated
fields are cache fields with their `formula`, a sort by value is the field's
`autoSortScope`, and a manual item order is the field's items in that order
without a `sortType`. Each cache carries the x14 `pivotCacheId` that slicer
caches name.

The report layout is each pivot field's `compact`, `outline`, `subtotalTop`,
`insertBlankRow` and `insertPageBreak`. Blank Rows sets `insertBlankRow` on
every row field. Repeat All Item Labels is Excel 2010's
`fillDownLabelsDefault`, and a field's own Repeat item labels its
`fillDownLabels`.

A pivot's `location` is its report body as the export writes it in cells, with
the offsets of its first header row, first data row and first data column, as
Excel saves a PivotTable it built. A pivot without computed output gets a
one-cell location, which Excel lays out when it refreshes the cache on load.
Each pivot sets Excel 2010's `hideValuesRow`, so no row holds the Values
field's own label, as in Sheetwrite's output. Pivots and caches are written as
created and updated in the current Excel version (8), as Excel saves them.
Excel treats a pivot last updated in Excel 2007 (version 3) as one in
compatibility mode and drops its slicers and timelines.

The reader captures Excel's rendered pivot values in `pivot.savedOutput` and
removes them from ordinary source cells. Sheetwrite never shows those values:
it calculates the pivot again. Snapshots and collaboration carry the
saved output, and XLSX export writes it back when no fresh rendered values
replace it. `setPivot` removes saved output because it no longer matches the
changed definition.

Imported pivots that Sheetwrite cannot read are different: their original parts
are kept only while the workbook is unchanged. Editing the workbook drops those
parts under the [XLSX preservation policy](/docs/import-export/kept-parts-and-round-trips/), with a warning. This does
not drop represented pivot definitions.
