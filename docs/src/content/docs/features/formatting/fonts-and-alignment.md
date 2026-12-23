---
title: Fonts and alignment
description: Set the font family, size, emphasis, horizontal and vertical alignment, indent, orientation, Shrink to fit and text wrap of cells.
order: 20
icon: type
---

The `font` and `alignment` of a [`Style`](/docs/features/formatting/styles/#cell-styles) set a cell's font, its alignment and its text wrap, with Excel's names and sizes in points. The `grid.actions` commands change the same fields for the selection.

```ts prelude="core" partial="requires the initialized grid and sales data from Full setup" title="Fonts, alignment and wrap"
grid.styleRange(
  { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
  {
    font: { name: "Georgia", size: 12, bold: true },
    alignment: { vertical: "top", wrapText: true },
  },
);
grid.setSelection({
  kind: "range",
  range: { sheet: "sheet1", start: { row: 1, col: 0 }, end: { row: 3, col: 1 } },
});
grid.actions.setFontFamily("Calibri");
grid.actions.stepFontSize(1);
grid.actions.setVerticalAlign("bottom");
```

<div class="sw-grid-result" data-caption="Result: A1 is bold, 12 pt Georgia, wrapped and top-aligned. A2:B4 use Calibri at 11 pt and align to the bottom.">

| <strong>Quarterly sales for the north and east regions</strong> | |
| --- | ---: |
| North | 120 |
| East | 95 |
| West | 80 |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Fonts, alignment and wrap"
import { createGrid, initSheetwrite, type ColumnarData, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [
    {
      id: "sheet1",
      name: "Sheet1",
      rowCount: 4,
      columns: [
        { key: "region", header: "Region", width: 180 },
        { key: "sales", header: "Sales", width: 100 },
      ],
    },
  ],
};
const data: ColumnarData = {
  rowCount: 4,
  columns: {
    region: ["Quarterly sales for the north and east regions", "North", "East", "West"],
    sales: [null, 120, 95, 80],
  },
};

await initSheetwrite();
const grid = createGrid(host, { workbook, data });

// Style one range directly.
grid.styleRange(
  { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
  {
    font: { name: "Georgia", size: 12, bold: true },
    alignment: { vertical: "top", wrapText: true },
  },
);

// Or select cells and run the same commands as the toolbar and ribbon.
grid.setSelection({
  kind: "range",
  range: { sheet: "sheet1", start: { row: 1, col: 0 }, end: { row: 3, col: 1 } },
});
grid.actions.setFontFamily("Calibri");
grid.actions.stepFontSize(1);
grid.actions.setVerticalAlign("bottom");

console.log(grid.store.getCell({ sheet: "sheet1", row: 1, col: 0 }).style?.font?.size);
// 11 (the theme's 13px rounds to 10 pt, and the next standard size is 11 pt)
```

A1 shows a bold, 12 pt Georgia title that wraps and starts at the top of the cell. A2:B4 paint in Calibri at 11 pt, at the bottom of their rows.

</details>

## Font and alignment fields

All fields are optional. In a cell's style, a field that is left out is off or has its default. In a change, such as `styleRange`, it stays as it is, so `{ font: { bold: false } }` turns bold off and changes nothing else.

`font`:

| Field | Type | Effect |
| --- | --- | --- |
| `name` | `string` | One font family, for example `"Calibri"`, of at most 31 characters. Without one, the cell uses the [workbook default font](/docs/features/formatting/styles/#the-workbook-default-font), else the theme font. A font that the browser does not have falls back to them too. |
| `size` | `number` | Font size in points, 1 to 409.55. Without one, the cell uses the workbook default font's size, else the theme font's. |
| `color` | `Color` | Text color: `"#1f3a5f"`, or a color of the workbook's theme such as `{ theme: "accent1", tint: 0.4 }`. See [Colors](/docs/features/formatting/styles/#colors). |
| `bold`, `italic`, `strikethrough` | `boolean` | Bold, italic or struck-through text. |
| `underline` | `"none" \| "single" \| "double" \| "singleAccounting" \| "doubleAccounting"` | Excel's underlines. Single and Double underline the text; the accounting underlines sit lower and run across the cell, or under a number only its digits. |

A font also has Excel's `position` (superscript and subscript), `outline`, `shadow`, `condense`, `extend`, `themeFont`, `family` and `characterSet`. XLSX files keep them; the grid does not paint them.

`alignment`:

| Field | Type | Effect |
| --- | --- | --- |
| `horizontal` | see [below](#horizontal-alignment) | Excel's Format Cells › Alignment › Horizontal. Left and Right keep their side on a [right-to-left sheet](/docs/features/grid/options-and-presentation/#right-to-left-sheets) too. |
| `vertical` | `"top" \| "center" \| "bottom" \| "justify" \| "distributed"` | Vertical alignment. `"bottom"` is the default, as in Excel. `"justify"` puts the first line at the top of the cell and the last at the bottom; `"distributed"` leaves the same space above, between and below the lines. Both wrap the text. |
| `indent` | `number` | Indent level, a whole number from 0 to 250. Each level moves left-aligned text right, right-aligned text left, and distributed text in from both edges, by about one character (9 px at 100 % zoom). Other alignments ignore it. |
| `wrapText` | `boolean` | Wrap text onto more lines inside the cell. |
| `shrinkToFit` | `boolean` | Draw text wider than its cell in a smaller font, so it fits. Text that wraps keeps its size. |
| `rotation` | `{ degrees: number } \| { stacked: true } \| { byContext: true }` | Orientation: a whole angle from -90 to 90, counterclockwise, or `stacked` for upright letters below each other (Excel's Vertical Text). |

### Horizontal alignment

| Value | Excel | Effect |
| --- | --- | --- |
| `"general"` | General | The default: TRUE and FALSE centered, numbers and dates at the right, and text by its own direction: at the left, or at the right when its first letter is in a right-to-left script such as Hebrew or Arabic. |
| `"left"` | Left (Indent) | Text starts at the left edge, `indent` levels in. |
| `"center"` | Center | Text is centered. |
| `"right"` | Right (Indent) | Text ends at the right edge, `indent` levels in. |
| `"fill"` | Fill | The text repeats as many whole times as fit across the cell. It never spills. |
| `"justify"` | Justify | The text wraps, and each line that wraps is spread to both edges; a paragraph's last line stays on the left. |
| `"centerAcrossSelection"` | Center Across Selection | The text is centered over its cell and the empty cells to its right that also have this alignment, without a merge. No gridline is drawn through it. |
| `"distributed"` | Distributed (Indent) | The text wraps, and every line is spread to both edges, `indent` levels in from each. A line of one word is centered. |

```ts prelude="core" partial="requires the initialized grid from Full setup" title="Excel's alignment options"
const cells = (row: number, col: number, end_col = col) => ({
  sheet: "sheet1",
  start: { row, col },
  end: { row, col: end_col },
});
// A1:C1 hold a title in A1: center it over the three cells without merging them.
grid.styleRange(cells(0, 0, 2), { alignment: { horizontal: "centerAcrossSelection" } });
// Turn B2 up, indent A3 two levels, and shrink A4 to fit its cell.
grid.styleRange(cells(1, 1), { alignment: { rotation: { degrees: 90 } } });
grid.styleRange(cells(2, 0), { alignment: { horizontal: "left", indent: 2 } });
grid.styleRange(cells(3, 0), { alignment: { shrinkToFit: true } });
```

Paint, row and column auto-fit, snapshots, the clipboard and hyperlink styles all honor these fields. Row auto-fit makes room for turned and stacked text, and for text that Justify or Distributed wraps.

## Grid actions

`grid.actions` holds the commands behind the toolbar and the ribbon. Each command applies to every cell of the current selection. It does nothing when the grid is read-only or the selection is empty.

| Command | Effect |
| --- | --- |
| `setFontFamily(family: string \| null)` | Sets `font.name`. `null` sets the default font. |
| `setFontSize(size: number \| null)` | Sets `font.size`, in points. `null` sets the default size. |
| `stepFontSize(direction: 1 \| -1)` | Steps the focus cell's font size to the next larger (`1`) or smaller (`-1`) standard size, and applies it to the selection. |
| `setAlign(align)`, `setVerticalAlign(align)` | Set `alignment.horizontal` and `alignment.vertical`. |
| `toggleWrap()` | Sets `alignment.wrapText` to the opposite of what the focus cell shows. |
| `stepIndent(direction: 1 \| -1)` | Moves the text one indent level in (`1`) or out (`-1`) from the focus cell's level, from 0 to 250. As Excel's Increase Indent, `1` keeps a right or distributed alignment and makes any other one `"left"`. |
| `setTextRotation(rotation: TextRotation \| null)` | Sets `alignment.rotation`. `null` returns the text to horizontal. |
| `toggleBold()`, `toggleItalic()`, `toggleUnderline()`, `toggleStrikethrough()` | Turn the field on or off, from what the focus cell shows. |

`stepFontSize` uses Excel's standard sizes, in points: 8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72.

- The start size is the one the focus cell shows, rounded to the nearest half point.
- Above 72 pt, a step up goes to the next multiple of 10 points. Below 8 pt, a step down removes 1 point and stops at 1 pt.

The ribbon's font list calls `setFontFamily` (an empty name sends `null`). Its size box calls `setFontSize`. Increase Font Size and Decrease Font Size call `stepFontSize(1)` and `stepFontSize(-1)`. Top Align, Middle Align and Bottom Align call `setVerticalAlign`, and Wrap Text calls `toggleWrap`. Decrease Indent and Increase Indent call `stepIndent(-1)` and `stepIndent(1)`.

The Orientation menu has Excel's choices: Angle Counterclockwise (45°), Angle Clockwise (-45°), Vertical Text, Rotate Text Up (90°) and Rotate Text Down (-90°). A choice the active cell already has returns the text to horizontal, as in Excel. Format Cell Alignment opens Format Cells on its Alignment tab, `grid.actions.formatCells({ tab: "alignment" })`.

Format Cells › Alignment has Excel's layout: Horizontal with its Indent, Vertical, Wrap text and Shrink to fit, and Orientation with the Vertical Text button, a dial to drag and the Degrees box. Indent applies only to Left, Right and Distributed, and Shrink to fit only to text that does not wrap, so the dialog turns them off otherwise.

```ts prelude="core" partial="requires a selection in the grid" title="Shrink the font and wrap"
grid.actions.stepFontSize(-1);
grid.actions.toggleWrap();
grid.actions.setFontSize(null); // back to the default size
```

## In XLSX files

These fields have the meaning and the limits that they have in Excel, so an XLSX file keeps each of them, and an imported file looks as it does there. Text at the bottom of its cell is the default in both.

## Edge cases and limits

- `wrapText` applies to text, not to numbers. A number in General that does not fit its cell first takes fewer decimals, then scientific notation; see [Number formats](/docs/features/formatting/number-formats/). A number that still does not fit, or one in another format, paints as `#` characters.
- A wrapped block that is taller than its cell starts at the top of the cell, whatever its vertical alignment.
- Text that does not wrap can spill past its cell: left-aligned text to the right, right-aligned text to the left, and centered text to both sides. It spills only into empty cells and, as in Excel, no gridline is drawn through it. Numbers never spill.
- Turned, stacked, filled and justified text stays inside its cell. A row's height does not follow turned text by itself; auto-fit the row to make room.
- Center Across Selection spans only the empty cells the grid has painted to the right of the text: the cells of a scrolled-off column do not count until they show.
- Native boolean values are centered unless `alignment.horizontal` overrides it.
- A font that the browser does not have falls back to the theme font.

## See also

- [Styles and themes](/docs/features/formatting/styles/#cell-styles) for fills, borders and colors.
- [Number formats](/docs/features/formatting/number-formats/)
- [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/) for the toolbar.
- [XLSX export](/docs/import-export/xlsx-export/)
- [`GridActions`](/docs/api/core/grid-actions/), [`FontStyle`](/docs/api/core/font-style/) and [`Alignment`](/docs/api/core/alignment/) API reference.
