---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
"@sheetwrite/queries": patch
---

A style has Excel's properties, names and units, and the cells of XLSX files keep all of it: theme colors with their tint, all 13 border styles, superscript, a font's family and character set, the reading order, and whether a cell is locked or hides its formula. Before, a file lost them when it was opened and saved.

- **Off stays off.** In a bold column, the Bold button can turn bold off for a cell. The same goes for italic, underline, strikethrough and wrap, also after saving, in XLSX files and after undo.
- **A cell's format is whole, as in Excel.** A cell shows its own format, else its column's, else the workbook's `plainStyle`, and never a mix. So a later change of a column's format doesn't reach cells that have their own. `styleRange` and the ribbon start from what a cell shows, so making a cell bold keeps its column's fill.
- **A column of an XLSX file has the number format that the file gives it,** as in Excel. Before, it took the format that all its formatted cells had. With one cell in `0.00%`, typing 5 into an empty cell below it showed a percentage; now it shows 5.
- **Dates and amounts from XLSX files look as in Excel.** A file names Excel's built-in formats only by number, and 15 of them had another format here or none. The short date, for example, showed 12-24-26 and now shows 12/24/2026.
- **The cell editor shows text where the cell does.** In a tall row it was always in the middle, also over text at the top.
- **Wrong styles are refused** with a message that names the field, such as "style.bold doesn't exist. In a style, it is font.bold."

**Breaking:** the type `CellStyle` is gone; use `Style`. Sizes are in points, not pixels.

```ts
// Before
grid.styleRange(range, {
  bold: true,
  fontFamily: "Georgia",
  fontSize: 16,
  color: "#1f3a5f",
  backgroundColor: "#eef1f5",
  align: "right",
  verticalAlign: "middle",
  wrap: true,
  textRotation: 45,
  numberFormat: "0.0%",
  border: { all: { color: "#cccccc", width: 1 }, bottom: { color: "#111111", width: 2 } },
});

// After
const thin = { style: "thin", color: "#cccccc" } as const;
grid.styleRange(range, {
  font: { bold: true, name: "Georgia", size: 12, color: "#1f3a5f" },
  fill: { solid: "#eef1f5" },
  alignment: {
    horizontal: "right",
    vertical: "center",
    wrapText: true,
    rotation: { degrees: 45 },
  },
  numberFormat: { code: "0.0%" },
  borders: { left: thin, right: thin, top: thin, bottom: { style: "medium", color: "#111111" } },
});
```

**Breaking:** text is at the bottom of its cell, as in Excel. It was in the middle. To have the old look, set it once:

```ts
const workbook: Workbook = { ...rest, plainStyle: { alignment: { vertical: "center" } } };
```

**Breaking:** 0.9.0 doesn't open workbooks, edits or version histories that 0.8 or older saved. Save each workbook as an XLSX file with 0.8 and open that file. Values, formulas, rules, charts, PivotTables and nearly all formats come along. These don't: the format of column headers (`headerStyle`) and number formats in conditional formats, which the import's warnings name, and colors that aren't written as `#rrggbb`, such as `red`, which 0.8 leaves out of the file without a warning. A border of width 3 gets width 2, and a date column without a number format now shows dates. Keep the old workbook until you have looked at the new one. `schemaVersion` in a snapshot is now `2`; one with `1` is refused with a message that says this.

**Also breaking:**

- `getCell(...).style` is `null` for a cell without a format of its own. It was `{}`.
- `getFocusCellStyle()`, the `styles` of `getVisibleWindow()` and custom cell renderers give a `PaintedStyle`: what the grid paints, with colors as `#rrggbb` and sizes in pixels.
- `grid.actions.setFontSize(size)` takes points. `setVerticalAlign("middle")` is `setVerticalAlign("center")`, and `setTextRotation(45)` is `setTextRotation({ degrees: 45 })`.
- Colors are `#rrggbb`; other CSS colors are refused.
- `sanitizeCellStyle` and `isCellFontFamily` are gone. The engine checks every style, and a font name can be any text of up to 31 characters.
- `CellAlign`, `CellVerticalAlign`, `CellTextRotation` and `CellUnderline` are now fields of `Alignment` and `FontStyle`. `CellBorders` is `Borders`, `CellBorder` is `Border`, `CellPatternStyle` is `PatternStyle`, and `CellGradientFill` is `Gradient`.
