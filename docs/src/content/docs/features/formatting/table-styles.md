---
title: Tables and table styles
description: Make a range an Excel table, draw it in one of Excel's table styles, and change it from Table Design.
---

A workbook table is a named range with a header row and, optionally, a total row. Formulas refer to it by name (`=SUM(Table1[Sales])`), and Excel opens it as a table. The grid draws each table in its Excel table style.

## Make a table

**Insert › Tables › Table**, **Home › Styles › Format as Table**, Ctrl+L or Ctrl+T open Excel's **Create Table** dialog:

- **Where is the data for your table?** starts on the selected range, or on the current region around the active cell.
- **My table has headers** starts checked when the first row looks like headers. Without headers, a row of Column1, Column2… is inserted above the data.

OK makes the range a table named Table1, Table2 and so on, as one undoable step. A range that overlaps another table is refused with Excel's message, "A table can't overlap another table." Merged cells in the range are unmerged, as Excel does.

```ts prelude="core" partial="requires a grid with data" title="Open Create Table in a style"
grid.actions.createTable({ style: "TableStyleMedium9" });
```

## Table styles

The grid draws Excel's 60 built-in styles: Light 1 to 21, Medium 1 to 28 and Dark 1 to 11. A new table gets Excel's default, `TableStyleMedium2`, with banded rows. A table imported from XLSX keeps its style and draws in it.

- **Under the cell's own format.** A fill, a font colour or a border set on a cell draws over the table style, as Excel's direct formatting does.
- **Light and dark themes.** Colours come from the grid's theme: tints mix toward its background and shades toward its text colour, so a style reads on a dark background. On a white background the tints are Excel's.
- **Each part.** The header row's fill and bold text, banded rows, banded columns, the first and last column, and the total row draw when the table's options turn them on.

A custom table style from an XLSX file is kept and written back, but the grid doesn't draw it.

## Format as Table

**Home › Styles › Format as Table** opens Excel's gallery of Light, Medium and Dark thumbnails, drawn in the grid's theme. With the active cell in a table, a pick changes that table's style. Elsewhere it opens Create Table and makes the table in the picked style.

## Table Design

While the active cell is in a table, the ribbon shows Excel's **Table Design** tab:

| Group | Command | What it does |
| --- | --- | --- |
| Properties | Table Name | Renames the table; formulas that refer to it follow. Excel's messages refuse a name that isn't valid or is taken. |
| Properties | Resize Table | Excel's dialog: the header row stays in its row and the new range overlaps the old one. Columns that stay keep their names. |
| Table Style Options | Header Row | Off, the header row leaves the table, its cells are emptied and the filter buttons go, as Excel turns AutoFilter off with it; the column names stay. On, the names come back in the row above the data. A value in that row refuses it with Excel's message, because a table's cells never shift in part. |
| Table Style Options | Total Row | A row under the data with "Total" and a `SUBTOTAL` of the last column, as Excel writes it. Cells under the table shift down to make room. |
| Table Style Options | Banded Rows, Banded Columns, First Column, Last Column | The style's parts, saved with the table. |
| Table Style Options | Filter Button | Whether Excel shows the table's filter buttons, saved and written to XLSX. The grid doesn't draw them on the header: its [AutoFilter](/docs/features/data/autofilter/) is one per sheet, and a table's own filter rules are kept for Excel, not applied. |
| Table Styles | Quick Styles | The same gallery as Format as Table. |

Each change is one undoable step and syncs like any other edit.
