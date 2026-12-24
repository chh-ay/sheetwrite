---
title: Conditional formats
headTitle: Conditional formatting
description: "Conditional formatting as in Excel: comparison, text, date, top, average, duplicate and formula rules, colour scales, data bars and icon sets."
order: 40
icon: conditional
glyph: conditionalFormatting
---

A conditional format is an ordered rule on a sheet: when a cell in the rule's range matches the predicate, the rule's [`Style`](/docs/features/formatting/styles/#cell-styles) paints over the cell's own style. It changes only what it sets, so `{ font: { bold: false } }` takes bold away and leaves the color.

```ts prelude="core" partial="requires the initialized grid and score data from Full setup" title="Style scores and late names"
const scores = { sheet: "sheet1", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } };
grid.setConditionalFormats([
  {
    range: scores, when: { kind: "lessThan", value: 50 },
    style: { font: { color: "#b91c1c", bold: true } }, stopIfTrue: true,
  },
  { range: scores, when: { kind: "formula", source: "=B1>=90" }, style: { fill: { solid: "#dcfce7" } } },
  { range: scores, when: { kind: "equal", value: null }, style: { fill: { solid: "#fef3c7" } } },
  {
    range: { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } },
    when: { kind: "contains", text: "late" }, style: { font: { italic: true } },
  },
]);
```

<div class="sw-grid-result">

| Ana | 92 |
| --- | ---: |
| <em>Ben (late)</em> | <strong>48</strong> |
| Chen | 75 |
| Dee | |

<figcaption>Result: 92 has a green <code>#dcfce7</code> fill, 48 is bold red (<code>#b91c1c</code>) and 75 has no rule style. The blank B4 has a yellow <code>#fef3c7</code> fill, and Ben (late) is italic.</figcaption>

</div>

<details>
<summary>Full setup</summary>

```ts compile runnable title="Conditional formats"
import {
  createGrid,
  initSheetwrite,
  type ColumnarData,
  type ConditionalFormatRule,
  type Workbook,
} from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const scores = { sheet: "sheet1", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } };
const rules: ConditionalFormatRule[] = [
  // First rule wins, and a match stops the later rules for that cell.
  {
    range: scores,
    when: { kind: "lessThan", value: 50 },
    style: { font: { color: "#b91c1c", bold: true } },
    stopIfTrue: true,
  },
  // Relative references move with each cell of the range: B1, B2, B3, B4.
  { range: scores, when: { kind: "formula", source: "=B1>=90" }, style: { fill: { solid: "#dcfce7" } } },
  { range: scores, when: { kind: "equal", value: null }, style: { fill: { solid: "#fef3c7" } } },
  {
    range: { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } },
    when: { kind: "contains", text: "late" },
    style: { font: { italic: true } },
  },
];

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [
    {
      id: "sheet1",
      name: "Sheet1",
      rowCount: 4,
      columns: [
        { key: "name", header: "Name", width: 160 },
        { key: "score", header: "Score", width: 100 },
      ],
      conditionalFormats: rules,
    },
  ],
};
const data: ColumnarData = {
  rowCount: 4,
  columns: {
    name: ["Ana", "Ben (late)", "Chen", "Dee"],
    score: [92, 48, 75, null],
  },
};

await initSheetwrite();
const grid = createGrid(host, { workbook, data });

const view = grid.store.getVisibleWindow("sheet1", { start: 0, end: 4 }, [1]);
console.log(view.styles[view.styleIds[0]!]?.backgroundColor); // "#dcfce7" (92 >= 90)
console.log(view.styles[view.styleIds[1]!]?.color); // "#b91c1c" (48 < 50)
```

The score 92 paints on a green fill, 48 paints in bold red, 75 has no rule style, and the blank score paints on a yellow fill. "Ben (late)" is italic.

</details>

To replace the rules of the active sheet at runtime, call `grid.setConditionalFormats(rules)`. It commits one `setSheetMeta` operation with the new list:

```ts prelude="core" partial="requires surrounding host state" title="Replace the active sheet's rules"
grid.setConditionalFormats([
  {
    range: { sheet: "sheet1", start: { row: 0, col: 1 }, end: { row: 99, col: 1 } },
    when: { kind: "greaterThan", value: 100 },
    style: { fill: { solid: "#dbeafe" } },
  },
]);
```

## Rule fields

`ConditionalFormatRule`:

| Field | Type | Effect |
| --- | --- | --- |
| `range` | `Range` | The cells the rule checks: its first area. It must be on the sheet that holds the rule and inside the sheet's rows and columns. |
| `ranges` | `Range[]` | Further areas the rule checks, after `range`, as Excel's Applies to lists several (`A5:A6,A1:A2`). Each must be on `range`'s sheet and inside it. At most 1,024 areas in all (`MAX_CONDITIONAL_FORMAT_AREAS`). |
| `when` | `ConditionalFormatPredicate` | The condition. |
| `style` | `CellStyle` | The style that paints when the condition matches. |
| `stopIfTrue` | `boolean` | When the rule matches a cell, later rules are not checked for that cell. |

Rules live in `Sheet.conditionalFormats` (and `SheetSnapshot.conditionalFormats`). A `setSheetMeta` operation with `patch.conditionalFormats` replaces the list.

## Predicates

`ConditionalFormatPredicate`:

| `kind` | Fields | Matches when |
| --- | --- | --- |
| `"greaterThan"` | `value: number` | The cell holds a number greater than `value`. |
| `"lessThan"` | `value: number` | The cell holds a number less than `value`. A blank cell does not match. |
| `"equal"` | `value: number \| string \| null` | The cell holds the same number, or exactly the same text (case-sensitive). `value: null` matches blank cells. |
| `"contains"` | `text: string`, `matchCase?: boolean` | The cell holds text that contains `text`. The match ignores case unless `matchCase` is `true`. An empty `text` matches nothing. |
| `"formula"` | `source: string` | The formula is true for the cell. `source` starts with `=`. |
| `"compare"` | `operator`, and `value`, or `min` and `max` for `between` and `notBetween` | Excel's Cell Value rule: `equal`, `notEqual`, `greaterThan`, `lessThan`, `greaterThanOrEqual`, `lessThanOrEqual`, `between` or `notBetween`. An operand is a number or a formula such as `"=$B$1"` or `'="North"'`. It compares as an Excel formula does: a blank cell is 0 against a number, text is greater than any number and compares without case, and `between` includes both bounds in either order. |
| `"text"` | `operator`, `text: string` | Excel's Specific Text rule: the cell's text does not contain (`notContains`), begins with (`beginsWith`) or ends with (`endsWith`) `text`, without case. A number is read as it is written. |
| `"noBlanks"` | none | The cell is not blank and not only spaces. |
| `"errors"`, `"noErrors"` | none | The cell shows an error, or does not. |
| `"date"` | `period` | Excel's A Date Occurring: the cell's date falls `yesterday`, `today`, `tomorrow`, in the `last7Days`, `lastWeek`, `thisWeek`, `nextWeek`, `lastMonth`, `thisMonth` or `nextMonth`. |
| `"top"` | `rank`, `percent?`, `bottom?` | The number is among the `rank` highest (lowest with `bottom`) numbers of the range, or among `rank` percent of them, at least one. Ties of the last one match too. |
| `"average"` | `below?`, `orEqual?`, `stdDev?` | The number is above (below) the mean of the range's numbers, or `stdDev` (1 to 3) sample standard deviations past it. |
| `"duplicates"`, `"unique"` | none | The value occurs more than once in the range (or once). Text compares without case; blank cells never match. |

A formula, and a formula operand, is anchored at the top-left cell of the rule's first area (`range`). Relative A1 references move with each target cell, in every area, also an area above or left of the first; `$`-absolute parts stay fixed. Formula rules are calculated again when the cells they depend on change. Top, average and duplicate rules read every cell of their areas together, including the cells off screen.

When rows or columns are inserted or deleted, each area moves on its own, and an area that is deleted goes; a rule with no area left goes. When the first area goes, the formulas are rewritten for the new first area. Cutting cells moves the areas inside the cut, and pasting over part of a rule leaves the rest of its areas as one rule, as Excel's Applies to keeps them.

When a sheet is renamed, the formulas that name it take the new name, in quotes when the name needs them, as in Excel: after `Data` becomes `Sales Data`, `=Data!$A$1>5` reads `='Sales Data'!$A$1>5`. Undoing the rename restores the formula as it was written.

When a sheet is removed, a formula on another sheet that reads it keeps its text except for the references to that sheet, which become `#REF!`, as in Excel: `=Data!$A$1>5` becomes `=#REF!>5`. Undoing the removal restores the formula.

## Colour scales, data bars and icon sets

Three kinds draw in the number cells of their range instead of applying `style` (give them `style: {}`). Each places its points with a `ConditionalThreshold`: `min` and `max` (the range's lowest and highest number), `autoMin` and `autoMax` (the same, or 0 when 0 is further out), `number`, `percent` (of the way from lowest to highest), `percentile` or `formula`. The value of `number`, `percent`, `percentile` and `formula` is a number or a formula.

```ts prelude="core" partial="requires the initialized grid from Full setup" title="Scale, bars and icons"
const column = (col: number) => ({ sheet: "sheet1", start: { row: 0, col }, end: { row: 3, col } });
grid.setConditionalFormats([
  {
    range: column(1),
    style: {},
    when: {
      kind: "colorScale",
      points: [
        { type: "min", color: "#F8696B" },
        { type: "percentile", value: 50, color: "#FFEB84" },
        { type: "max", color: "#63BE7B" },
      ],
    },
  },
  {
    range: column(1),
    style: {},
    when: { kind: "dataBar", min: { type: "autoMin" }, max: { type: "autoMax" }, color: "#638EC6" },
  },
  {
    range: column(1),
    style: {},
    when: {
      kind: "iconSet",
      icons: "3Arrows",
      thresholds: [
        { type: "percent", value: 0 },
        { type: "percent", value: 33 },
        { type: "percent", value: 67 },
      ],
    },
  },
]);
```

- **`colorScale`** has two or three `points`. A number takes the colour between the two points it falls between, blended in RGB; past either end it takes the end colour.
- **`dataBar`** draws a bar from `min` to `max`, between `minLength` and `maxLength` percent of the cell (0 and 100 by default). Negative numbers draw in `negativeColor` from an axis: `axisPosition: "automatic"` places it by the share of negative numbers, `"middle"` at the middle, and `"none"` draws every bar from the left edge. `gradient` (on by default) fades the bar to white; `borderColor` draws a border; `direction: "rightToLeft"` mirrors it.
- **`iconSet`** draws one of Excel's 20 sets (`3Arrows` to `5Boxes`) at the cell's left. `thresholds` has one entry per icon, lowest first; a number takes the icon of the highest threshold it reaches (`operator: ">"` makes the threshold exclusive). `reverse` flips the order, and `customIcons` picks any icon, or none, for each band.

`showValue: false` on a data bar or icon set hides the number and leaves the bar or icon.

## Home › Conditional Formatting

The ribbon's **Home › Styles › Conditional Formatting** menu has Excel's submenus ([Use conditional formatting to highlight information in Excel](https://support.microsoft.com/en-US/Excel/use-conditional-formatting-to-highlight-information-in-excel)). A new rule covers the selected areas, in selection order, and goes first in the list, as Excel puts a new rule at the top of Manage Rules. Each command is one undo step.

| Submenu | Commands |
| --- | --- |
| Highlight Cells Rules | Greater Than…, Less Than…, Between…, Equal To…, Text that Contains…, A Date Occurring…, Duplicate Values…, More Rules… |
| Top/Bottom Rules | Top 10 Items…, Top 10%…, Bottom 10 Items…, Bottom 10%…, Above Average…, Below Average…, More Rules… |
| Data Bars | Six colours, each with a gradient or a solid fill: bars from the lowest to the highest number (`autoMin`, `autoMax`). A gradient bar has a border in its colour. More Rules… |
| Color Scales | Excel's twelve scales: three colours at the lowest number, the 50th percentile and the highest, or two colours at the lowest and the highest. More Rules… |
| Icon Sets | Excel's twenty sets, Directional, Shapes, Indicators and Ratings, with bands at equal percents (33 and 67 for three icons). More Rules… |
| New Rule… | Excel's New Formatting Rule dialog. |
| Clear Rules | Clear Rules from Selected Cells takes the selection out of every rule; a rule that keeps cells on both sides keeps them as one rule over several areas. Clear Rules from Entire Sheet removes every rule of the sheet. |
| Manage Rules… | Excel's Conditional Formatting Rules Manager. |

The commands with **…** in Highlight Cells Rules and Top/Bottom Rules open Excel's small dialog: the value, two values for Between, a rank for Top/Bottom, a date period or Duplicate/Unique, and **with** one of Excel's formats (Light Red Fill with Dark Red Text, the default, Yellow Fill with Dark Yellow Text, Green Fill with Dark Green Text, Light Red Fill, Red Text, Red Border) or **Custom Format…**, which opens Format Cells. The value box opens filled from the selection, as Excel's does, so the rule shows on the cells at once: Greater Than and Less Than with the midpoint of the selection's lowest and highest numbers, Between with the points a quarter and three quarters of the way between them, and Equal To with the active cell's value. The [`highlight-rule-defaults`](https://github.com/chh-ay/sheetwrite/blob/develop/docs/contributing/excel-checks/highlight-rule-defaults.md) Excel check compares these values with Excel's. A typed value is read as Excel reads it: a number, a formula when it starts with `=`, else text. Relative references in a typed formula are read from the active cell, and the rule stores them for its top-left cell. OK keeps the dialog open, with a message, while a box is empty or a rank is not a whole number from 1 to 1,000 (100 for a percent).

**New Rule…** and **More Rules…** open New Formatting Rule. More Rules… opens it on its submenu's rule type: Format only cells that contain for Highlight Cells Rules, Format only top or bottom ranked values for Top/Bottom Rules, and Format all cells based on their values with Data Bar, 2-Color Scale or Icon Sets. The six rule types are Excel's:

| Rule type | Edits |
| --- | --- |
| Format all cells based on their values | 2-Color Scale and 3-Color Scale: each point's type (Lowest Value, Number, Percent, Formula, Percentile, Highest Value), value and colour. Data Bar: the minimum and maximum (Automatic and the same types), Solid or Gradient fill, its colour, No Border or Solid Border and its colour, Bar Direction, Show Bar Only. Icon Sets: Icon Style, Reverse Icon Order, Show Icon Only, and for each icon but the lowest, `>=` or `>` a value of a type. |
| Format only cells that contain | Cell Value with Excel's eight comparisons, Specific Text (containing, not containing, beginning with, ending with), Dates Occurring, Blanks, No Blanks, Errors, No Errors. |
| Format only top or bottom ranked values | Top or Bottom, the rank, % of the selected range. |
| Format only values that are above or below average | Above, below, equal or above, equal or below, or 1, 2 or 3 standard deviations above or below. |
| Format only unique or duplicate values | Duplicate or unique. |
| Use a formula to determine which cells to format | A formula that starts with `=`. |

**Format…** opens Format Cells for the rule's format, over the rule dialog, and Preview shows the result. Data bars keep the negative-bar and axis settings they have; New Formatting Rule gives a new bar Excel's red negative bars and automatic axis.

**Manage Rules…** opens Excel's Conditional Formatting Rules Manager. **Show formatting rules for** lists the rules on the selected cells (Current Selection) or every rule of the sheet (This Worksheet), in the order they apply. Each row shows the rule, a picture of its format, its **Applies to** (`=$A$1:$A$8,$C$1`, which you can edit) and **Stop If True** (not for colour scales, data bars and icon sets, as in Excel). **New Rule…**, **Edit Rule…** (or a double-click), **Delete Rule**, **Duplicate Rule**, **Move Up** and **Move Down** change the list; **Apply** and **OK** replace the sheet's rules with it, as one undo step each, and **Cancel** leaves the sheet as the last Apply left it. Formulas show written for the active cell, as Excel shows them: a rule over B1 with `=B1>4` reads `=A1>4` with A1 active.

Excel previews a rule on the sheet while its small dialog is open; Sheetwrite applies it on OK.

On a desktop, a submenu opens beside its row on a click, a hover or Right, and Left goes back to the row. On a phone or touch screen, it opens in its menu's place, with Back first. **Alt, H, L** opens the menu with its KeyTips, Excel's letters.

## Order and precedence

Sheetwrite checks rules in array order.

- When more than one rule matches a cell, their styles merge. For a field that two rules both set, the earlier rule wins.
- A matching rule with `stopIfTrue: true` keeps every later rule out of that cell's match set.

For example, if rule 1 sets `{ color: "#111111", bold: true }` and rule 2 sets `{ color: "#222222", italic: true }`, and both match, the cell paints `#111111`, bold and italic. With `stopIfTrue` on rule 1, the cell paints `#111111` and bold only.

## XLSX import and export

Export writes each rule as a native conditional-format record, in array order as priority, and `stopIfTrue` as `stopIfTrue="1"`. A rule with a style gets a differential style (`dxf`).

| Sheetwrite predicate | XLSX rule |
| --- | --- |
| `greaterThan`, `lessThan`, `equal`, `compare` | `cellIs` with the same operator |
| `equal` with `value: null` | `containsBlanks` |
| `contains` | `containsText` |
| `contains` with `matchCase: true` | `expression`: `ISNUMBER(FIND("text", anchor))` |
| `text` | `notContainsText`, `beginsWith` or `endsWith` |
| `noBlanks`, `errors`, `noErrors` | `notContainsBlanks`, `containsErrors`, `notContainsErrors` |
| `date` | `timePeriod` |
| `top`, `average` | `top10`, `aboveAverage` |
| `duplicates`, `unique` | `duplicateValues`, `uniqueValues` |
| `colorScale` | `colorScale` |
| `dataBar` | `dataBar`, with an Excel 2010 (x14) extension for its axis, negative bars, border, lengths and direction |
| `iconSet` | `iconSet`; the x14 sets `3Stars`, `3Triangles` and `5Boxes` and custom icons go in the x14 extension, as Excel writes them |
| `formula` | `expression` (without the leading `=`) |

Import reads the same rule types back, in priority order, joining each x14 extension to the rule it extends. A data bar without one is an Excel 2007 bar: 10 % to 90 % of the cell, with no axis. An `expression` rule of the form `ISNUMBER(FIND("text", …))` imports as a case-sensitive `contains`.

Rule formulas (a `formula` source, formula operands and formula thresholds) use the file's spelling in the file and the editor's spelling in Sheetwrite, as cell formulas do: import reads `_xlfn.XOR(A1>1,B1>1)` as `=XOR(A1>1,B1>1)`, and export writes the prefix back ([Issue: An _xlfn. prefix is displayed in front of a formula](https://support.microsoft.com/en-us/office/issue-an-xlfn-prefix-is-displayed-in-front-of-a-formula-882f1ef7-68fb-4fcd-8d54-9fbb77fd5025)). Only the spelling changes: relative references stay written for the top-left cell of the rule's first area, in both directions, as in the file.

A rule's style in the file has only what the rule sets, and import and export keep it so.

## Edge cases and limits

- One sheet holds at most 65,536 rules (`MAX_CONDITIONAL_FORMAT_RULES`); Excel sets no number. Snapshot validation reports more as a `resource-limit` error at `sheets[n].conditionalFormats`.
- One formula predicate holds at most 8,192 characters (`MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH`).
- The store rejects a rule list in which a range is on another sheet or outside the sheet, a formula does not start with `=`, `stopIfTrue` is not a boolean, or a predicate's fields are out of range (a `top` rank past 1,000, a colour scale without two or three points, an icon set with another number of thresholds than icons).
- XLSX import drops these rules, each with a `format-loss` warning: rules whose type or fields Sheetwrite cannot represent (the warning names the type), x14 rules other than data bars and icon sets, rules with an invalid priority or differential style, formulas longer than 8,192 characters, formulas with external references, and rules past the limit. Unrepresentable differential styles do not enter the live model or the renderer.
- A rule whose `sqref` lists several areas imports as one rule over them all, in the order `sqref` lists them, and exports the same `sqref`.
- A rule that Excel's format cannot hold is saved in Sheetwrite's own part of the file, with a `format-loss` warning.
- LibreOffice does not write `stopIfTrue`. A file saved by LibreOffice loses it; this is a recorded LibreOffice difference.

## See also

- [Styles and themes](/docs/features/formatting/styles/#cell-styles) for what a `Style` can hold.
- [XLSX export](/docs/import-export/xlsx-export/#workbook-interchange)
- [Compatibility results](/docs/reference/compatibility-results/) for the checked conditional-format evidence.
- [`ConditionalFormatRule`](/docs/api/core/conditional-format-rule/), [`ConditionalFormatPredicate`](/docs/api/core/conditional-format-predicate/) and [`MAX_CONDITIONAL_FORMAT_RULES`](/docs/api/core/max-conditional-format-rules/) API reference.
