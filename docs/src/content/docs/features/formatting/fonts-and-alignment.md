---
title: Fonts and alignment
description: Set the font family, size, emphasis, horizontal and vertical alignment, indent, orientation, Shrink to fit and text wrap of cells.
order: 20
icon: type
---

`CellStyle` sets a cell's font, its alignment, and its text wrap, and the `grid.actions` commands apply the same fields to the selection.

```ts prelude="core" partial="requires the initialized grid and sales data from Full setup" title="Fonts, alignment and wrap"
grid.styleRange(
  { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
  { fontFamily: "Georgia", fontSize: 16, bold: true, wrap: true, verticalAlign: "top" },
);
grid.setSelection({
  kind: "range",
  range: { sheet: "sheet1", start: { row: 1, col: 0 }, end: { row: 3, col: 1 } },
});
grid.actions.setFontFamily("Calibri");
grid.actions.stepFontSize(1);
grid.actions.setVerticalAlign("bottom");
```

<div class="sw-grid-result" data-caption="Result: A1 is bold, 16 px Georgia, wrapped and top-aligned. A2:B4 use Calibri at 11 pt and align to the bottom.">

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
        { key: "region", header: "Region", width: 180, type: "text" },
        { key: "sales", header: "Sales", width: 100, type: "number" },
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
  { fontFamily: "Georgia", fontSize: 16, bold: true, wrap: true, verticalAlign: "top" },
);

// Or select cells and run the same commands as the toolbar and ribbon.
grid.setSelection({
  kind: "range",
  range: { sheet: "sheet1", start: { row: 1, col: 0 }, end: { row: 3, col: 1 } },
});
grid.actions.setFontFamily("Calibri");
grid.actions.stepFontSize(1);
grid.actions.setVerticalAlign("bottom");

console.log(grid.store.getCell({ sheet: "sheet1", row: 1, col: 0 }).style.fontSize);
// 14.666666666666666 (11 pt: the theme's 13px rounds to 10 pt, and the next standard size is 11 pt)
```

A1 shows a bold, 16 px Georgia title that wraps and starts at the top of the cell. A2:B4 paint in Calibri at 11 pt, at the bottom of their rows.

</details>

## Font and alignment fields

These `CellStyle` fields control text. All of them are optional.

| Field | Type | Effect |
| --- | --- | --- |
| `fontFamily` | `string` | One font family, for example `"Calibri"`. Without one, the cell uses the [workbook default font](/docs/features/formatting/styles/#the-workbook-default-font), else the theme font. |
| `fontSize` | `number` | Font size in CSS pixels. Without one, the cell uses the workbook default font's size, else the theme font's. |
| `bold` | `boolean` | Bold text. |
| `italic` | `boolean` | Italic text. |
| `underline` | `boolean \| "double" \| "singleAccounting" \| "doubleAccounting"` | Underlined text: `true` is Excel's Single underline, and the others are Excel's Double, Single Accounting and Double Accounting underlines. Single and Double underline the text; the accounting underlines sit lower and run across the cell, or under a number only its digits. XLSX files keep them as `<u val>`. |
| `strikethrough` | `boolean` | Struck-through text. |
| `color` | `string` | Hex text color, for example `"#111111"`. |
| `align` | `CellAlign` | Horizontal alignment, Excel's Format Cells › Alignment › Horizontal. Left and Right keep their side on a [right-to-left sheet](/docs/features/grid/options-and-presentation/#right-to-left-sheets) too. Omitted follows Excel's General rule, whatever the column type and the sheet's direction: TRUE and FALSE centered, numbers and dates at the right, and text by its own direction: at the left, or at the right when its first letter is in a right-to-left script such as Hebrew or Arabic. See [Horizontal alignment](#horizontal-alignment). |
| `verticalAlign` | `"top" \| "middle" \| "bottom" \| "justify" \| "distributed"` | Vertical alignment. Omitted means centered. `"justify"` puts the first line at the top of the cell and the last at the bottom; `"distributed"` leaves the same space above, between and below the lines. Both wrap the text. |
| `indent` | `number` | Indent level, an integer from 0 to 250, as Excel's Format Cells › Alignment › Indent sets it. Each level moves left-aligned text right, right-aligned text left, and distributed text in from both edges, by about one character (9 px at 100 % zoom). Other alignments ignore it. |
| `wrap` | `boolean` | Wrap text onto more lines inside the cell. |
| `shrinkToFit` | `boolean` | Draw text wider than its cell in a smaller font, so it fits, as Excel's Shrink to fit does. Text that wraps keeps its size. |
| `textRotation` | `number \| "vertical"` | Orientation: an angle in whole degrees from -90 to 90, counterclockwise, or `"vertical"` for letters stacked one under another (Excel's Vertical Text). |
| `ignoresColumn` | `boolean` | The cell shows nothing of its column's `cellStyle`, neither its font and alignment nor its fill and borders. What the cell's own style leaves out has its default. XLSX import sets it, because a cell in an Excel file never takes a format from its column. The column's `numberFormat` still applies to a cell without one. A column's `cellStyle` can't have it. |

### Horizontal alignment

`CellAlign` holds the choices of Excel's Horizontal list:

| Value | Excel | Effect |
| --- | --- | --- |
| `"left"` | Left (Indent) | Text starts at the left edge, `indent` levels in. |
| `"center"` | Center | Text is centered. |
| `"right"` | Right (Indent) | Text ends at the right edge, `indent` levels in. |
| `"fill"` | Fill | The text repeats as many whole times as fit across the cell. It never spills. |
| `"justify"` | Justify | The text wraps, and each line that wraps is spread to both edges; a paragraph's last line stays on the left. |
| `"centerAcrossSelection"` | Center Across Selection | The text is centered over its cell and the empty cells to its right that also have this alignment, without a merge. No gridline is drawn through it. |
| `"distributed"` | Distributed (Indent) | The text wraps, and every line is spread to both edges, `indent` levels in from each. A line of one word is centered. |

```ts prelude="core" partial="requires the initialized grid from Full setup" title="Excel's alignment options"
// A1:C1 hold a title in A1: center it over the three cells without merging them.
grid.styleRange(
  { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 0, col: 2 } },
  { align: "centerAcrossSelection" },
);
// Turn B2 up, indent A3 two levels, and shrink A4 to fit its cell.
grid.styleRange({ sheet: "sheet1", start: { row: 1, col: 1 }, end: { row: 1, col: 1 } }, { textRotation: 90 });
grid.styleRange(
  { sheet: "sheet1", start: { row: 2, col: 0 }, end: { row: 2, col: 0 } },
  { align: "left", indent: 2 },
);
grid.styleRange({ sheet: "sheet1", start: { row: 3, col: 0 }, end: { row: 3, col: 0 } }, { shrinkToFit: true });
```

Paint, row and column auto-fit, snapshots, the clipboard and hyperlink styles all honor these fields. Row auto-fit makes room for turned and stacked text, and for text that Justify or Distributed wraps.

### Font family names

`fontFamily` names one family. Sheetwrite draws it before the families of the cell's default font (the workbook default font and its fallbacks, else the theme font), so a font that the browser does not have falls back to them.

A valid name has 1 to 128 characters: letters, digits, spaces, `.`, `_` and `-`. It starts with a letter or a digit and does not end in a space. `isCellFontFamily(value)` from `@sheetwrite/core` applies this rule. The same rule guards snapshots, hyperlinks, the clipboard and XLSX import.

```ts prelude="core" partial="uses the font-name rule export" title="Check a font name"
import { isCellFontFamily } from "@sheetwrite/core";

isCellFontFamily("Segoe UI"); // true
isCellFontFamily("Arial, sans-serif"); // false: a comma is not allowed
```

## Grid actions

`grid.actions` holds the commands behind the toolbar and the ribbon. Each command applies to every cell of the current selection. It does nothing when the grid is read-only or the selection is empty.

| Command | Effect |
| --- | --- |
| `setFontFamily(family: string \| null)` | Sets the font family. `null` returns the cells to the column or theme font. |
| `setFontSize(size: number \| null)` | Sets the font size in CSS pixels. `null` returns the cells to the default. |
| `stepFontSize(direction: 1 \| -1)` | Steps the focus cell's font size to the next larger (`1`) or smaller (`-1`) standard size, and applies it to the selection. |
| `setVerticalAlign(align: CellVerticalAlign)` | Sets `verticalAlign`. |
| `toggleWrap()` | Sets `wrap` to the opposite of the focus cell's `wrap`. |
| `setAlign(align)` | Sets the horizontal alignment. |
| `stepIndent(direction: 1 \| -1)` | Moves the text one indent level in (`1`) or out (`-1`) from the focus cell's level, from 0 to 250. As Excel's Increase Indent, `1` keeps a right or distributed alignment and makes any other one `"left"`. |
| `setTextRotation(rotation: CellTextRotation \| null)` | Sets `textRotation`. `null` returns the text to horizontal. |
| `toggleBold()`, `toggleItalic()`, `toggleUnderline()`, `toggleStrikethrough()` | Turn the field on or off, from the focus cell's current value. |

`stepFontSize` uses Excel's standard sizes, in points: 8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72.

- The start size is the focus cell's `fontSize`. If the cell has none, it is the pixel size in the theme `font` (13 px when the theme font has no pixel size).
- Sheetwrite converts pixels to points at 96/72 pixels per point and rounds to the nearest half point.
- Above 72 pt, a step up goes to the next multiple of 10 points. Below 8 pt, a step down removes 1 point and stops at 1 pt.

The ribbon's font list calls `setFontFamily` (an empty name sends `null`). Its size box calls `setFontSize` with the points converted to pixels. Increase Font Size and Decrease Font Size call `stepFontSize(1)` and `stepFontSize(-1)`. Top Align, Middle Align and Bottom Align call `setVerticalAlign`, and Wrap Text calls `toggleWrap`. Decrease Indent and Increase Indent call `stepIndent(-1)` and `stepIndent(1)`.

The Orientation menu has Excel's choices: Angle Counterclockwise (45°), Angle Clockwise (-45°), Vertical Text, Rotate Text Up (90°) and Rotate Text Down (-90°). A choice the active cell already has returns the text to horizontal, as in Excel. Format Cell Alignment opens Format Cells on its Alignment tab, `grid.actions.formatCells({ tab: "alignment" })`.

Format Cells › Alignment has Excel's layout: Horizontal with its Indent, Vertical, Wrap text and Shrink to fit, and Orientation with the Vertical Text button, a dial to drag and the Degrees box. Indent applies only to Left, Right and Distributed, and Shrink to fit only to text that does not wrap, so the dialog turns them off otherwise.

```ts prelude="core" partial="requires a selection in the grid" title="Shrink the font and wrap"
grid.actions.stepFontSize(-1);
grid.actions.toggleWrap();
grid.actions.setFontSize(null); // back to the default size
```

## Vertical alignment in XLSX and LibreOffice

An XLSX cell with no vertical alignment is bottom-aligned in Excel, but an unset Sheetwrite cell paints centered. Import and export convert between the two defaults, so imported files look as they do in Excel. LibreOffice reads and writes the same XLSX attributes, and the LibreOffice round trip has no vertical-alignment differences.

Import (cell styles):

| XLSX `<alignment vertical>` | Sheetwrite `verticalAlign` |
| --- | --- |
| No `<alignment>`, or no `vertical` attribute | `"bottom"` |
| `bottom` | `"bottom"` |
| `top` | `"top"` |
| `center` | Unset (the grid default, centered) |
| `center`, in a column with another default | `"middle"` (an explicit value overrides the column default) |

A workbook with no styles part imports every cell as `"bottom"`.

Export (cell styles):

| Sheetwrite `verticalAlign` | XLSX `<alignment vertical>` |
| --- | --- |
| Unset | `center` |
| `"middle"` | `center` |
| `"top"` | `top` |
| `"bottom"` | No `vertical` attribute (the XLSX default) |

Export also writes the workbook's normal cell style with `vertical="center"`, so unstyled cells stay centered.

Conditional-format styles are differential: they change only the fields they set. For them, import maps `center` to `"middle"`, `top` and `bottom` to the same names, and a missing attribute to unset. Export writes only a value that the style sets (`"middle"` as `center`).

The other alignment options keep their XLSX names. `"centerAcrossSelection"` is `horizontal="centerContinuous"`; `"fill"`, `"justify"` and `"distributed"` and the vertical `"justify"` and `"distributed"` have the same names. `shrinkToFit` is `shrinkToFit="1"`. A `textRotation` from 0 to 90 is the same `textRotation`, an angle below zero is written as 90 plus its size (-45° is `135`), and `"vertical"` is `255`.

Fonts on import: only fonts other than the workbook default become a cell `fontFamily`.

## Edge cases and limits

- `wrap` applies to text, not to numbers. A number in General that does not fit its cell first takes fewer decimals, then scientific notation; see [Number formats](/docs/features/formatting/number-formats/). A number that still does not fit, or one in another format, paints as `#` characters.
- A wrapped block that is taller than its cell starts at the top of the cell, whatever its vertical alignment.
- Text that does not wrap can spill past its cell: left-aligned text to the right, right-aligned text to the left, and centered text to both sides. It spills only into empty cells and, as in Excel, no gridline is drawn through it. Numbers never spill.
- Turned, stacked, filled and justified text stays inside its cell. A row's height does not follow turned text by itself; auto-fit the row to make room.
- Center Across Selection spans only the empty cells the grid has painted to the right of the text: the cells of a scrolled-off column do not count until they show.
- Native boolean values are centered unless `CellStyle.align` overrides it.
- A font that the browser does not have falls back to the theme font.

## See also

- [Styles and themes](/docs/features/formatting/styles/#cellstyle) for the full `CellStyle` and borders.
- [Number formats](/docs/features/formatting/number-formats/)
- [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/) for the toolbar.
- [XLSX export](/docs/import-export/xlsx-export/)
- [`GridActions`](/docs/api/core/grid-actions/), [`CellStyle`](/docs/api/core/cell-style/) and [`isCellFontFamily`](/docs/api/core/is-cell-font-family/) API reference.
