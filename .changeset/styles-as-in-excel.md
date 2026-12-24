---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
"@sheetwrite/queries": patch
---

A style has Excel's properties, names and units, and XLSX files keep all of it: theme colors with their tint, all 13 border styles, superscript, a font's family and character set, and the protection of a cell. Before, a file lost them when it was opened and saved.

- **Off stays off.** In a bold column, the Bold button can turn bold off for a cell. The same goes for italic, underline, strikethrough and wrap, also after saving, in XLSX files and after undo.
- **A cell's format is whole, as in Excel.** A cell shows its own format, else its column's, else the workbook's `plainStyle`, and never a mix. `styleRange` and the ribbon start from what a cell shows, so making a cell bold keeps its column's fill.
- **A column of an XLSX file has the number format that the file gives it,** as in Excel. Before, it took the format that all its formatted cells had. With one cell in `0.00%`, typing 5 into an empty cell below it showed a percentage; now it shows 5.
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

**Breaking:** text is at the bottom of its cell, as in Excel. It was in the middle. A workbook saved by 0.8 keeps its look. To have the old look in a new workbook, set it once:

```ts
const workbook: Workbook = { ...rest, plainStyle: { alignment: { vertical: "center" } } };
```

A snapshot that your code writes by hand needs `plainStyle` too, `{}` for Excel's defaults. One without it counts as saved by 0.8.

**Also breaking:**

- `getCell(...).style` is `null` for a cell without a format of its own. It was `{}`.
- `getFocusCellStyle()`, the `styles` of `getVisibleWindow()` and custom cell renderers give a `PaintedStyle`: what the grid paints, with colors as `#rrggbb` and sizes in pixels.
- `grid.actions.setFontSize(size)` takes points. `setVerticalAlign("middle")` is `setVerticalAlign("center")`, and `setTextRotation(45)` is `setTextRotation({ degrees: 45 })`.
- Colors are `#rrggbb`. A saved workbook with another CSS color still opens: a transparent one gets the color that it had on white, and a color name other than the 17 basic ones is left out.
- `sanitizeCellStyle` and `isCellFontFamily` are gone. The engine checks every style, and a font name can be any text of up to 31 characters.
- `CellAlign`, `CellVerticalAlign`, `CellTextRotation` and `CellUnderline` are now fields of `Alignment` and `FontStyle`. `CellBorders` is `Borders`, `CellBorder` is `Border`, `CellPatternStyle` is `PatternStyle`, and `CellGradientFill` is `Gradient`.
