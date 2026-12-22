---
title: Toolbar and ribbon
description: Show the built-in toolbar or the Excel-style ribbon in a full or compact layout, and build your own buttons that stay in step with the grid's commands.
---

Set `config` to show the built-in toolbar, or `config: { ribbon: true }` to show an Excel-style ribbon instead. The toolbar, the full ribbon and the compact ribbon render one command model: the same commands, glyphs, enabled and pressed state, keyboard behavior and accessible names.

```ts prelude="core" partial="requires a host and the Budget workbook shown in Full setup" title="Show the ribbon"
const grid = createGrid(host, { workbook, config: { ribbon: true } });
console.log(grid.getCommandState("undo").disabled); // true: no history yet
```

<figure class="sw-chrome-result">
  <div class="sw-mini-ribbon" aria-label="Ribbon preview, Home tab selected">
    <div class="sw-mini-ribbon-tabs">
      <span data-active="true"><strong>Home</strong></span>
      <span>Insert</span>
      <span>Formulas</span>
      <span>Data</span>
      <span>View</span>
    </div>
    <div class="sw-mini-ribbon-groups">
      <section aria-label="Undo commands">
        <div>
          <span aria-disabled="true"><span class="sheetwrite-icon" data-icon="undo" aria-hidden="true"></span> Undo</span>
          <span aria-disabled="true"><span class="sheetwrite-icon" data-icon="redo" aria-hidden="true"></span> Redo</span>
        </div>
        <small>Undo</small>
      </section>
      <section aria-label="Clipboard commands">
        <div><span><span class="sheetwrite-icon" data-icon="paste" aria-hidden="true"></span> Paste ▾</span></div>
        <small>Clipboard</small>
      </section>
      <section aria-label="Font commands">
        <div>
          <span><span class="sheetwrite-icon" data-icon="bold" aria-hidden="true"></span> Bold</span>
          <span><span class="sheetwrite-icon" data-icon="italic" aria-hidden="true"></span> Italic</span>
          <span><span class="sheetwrite-icon" data-icon="underline" aria-hidden="true"></span> Underline</span>
        </div>
        <small>Font</small>
      </section>
    </div>
  </div>
  <figcaption>Result: a static preview of three Home command groups above the Budget sheet. Undo and Redo are disabled because there is no edit history.</figcaption>
</figure>

The ribbon appears above the grid with the Home, Insert, Formulas, Data, Review and View tabs. The File tab appears with the XLSX add-on or `config.keyboardSettings`.

[Try it live → Spreadsheet showcase](/showcases/spreadsheet/)

<details>
<summary>Full setup</summary>

```ts compile title="Grid with the Excel-style ribbon"
import { createGrid, initSheetwrite, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "480px";

const workbook: Workbook = {
  activeSheet: "budget",
  sheets: [
    {
      id: "budget",
      name: "Budget",
      rowCount: 100,
      columns: [
        { key: "item", header: "Item", width: 200, type: "text" },
        { key: "cost", header: "Cost", width: 120, type: "number" },
      ],
    },
  ],
};

await initSheetwrite();
const grid = createGrid(host, { workbook, config: { ribbon: true } });
console.log(grid.getCommandState("undo").disabled); // true: no history yet
```

</details>

## Ribbon

The ribbon has these tabs, with Excel's group names, labels and order:

| Tab | Groups and controls |
| --- | --- |
| File | **Import**: Import XLSX, when the XLSX add-on is installed. **Options**: Keyboard Shortcuts, with `config.keyboardSettings`. |
| Home | **Undo**. **Clipboard**: Paste split button. **Font**: font name and size boxes, grow and shrink, bold, italic, underline, strikethrough, Borders, Fill Color and Font Color palettes. **Alignment**: top, middle, bottom, Orientation (Angle Counterclockwise, Angle Clockwise, Vertical Text, Rotate Text Up, Rotate Text Down, Format Cell Alignment), wrap, left, center, right, Decrease Indent, Increase Indent, Merge & Center. **Number**: format box, currency, percent, comma, more and fewer decimals. **Styles**: Conditional Formatting (Highlight Cells Rules, Top/Bottom Rules, Data Bars, Color Scales and Icon Sets submenus, New Rule…, the Clear Rules submenu, Manage Rules…), Format as Table. **Cells**: Insert (Insert Cells…, rows and columns), Delete (Delete Cells…, rows and columns), Format (AutoFit, hide and unhide, Format Cells…). **Editing**: AutoSum, Clear, Sort & Filter, Find. |
| Insert | **Rows & Columns**: Insert (Insert Cells…, rows above or below, columns left or right), Delete (Delete Cells…, rows or columns). **Tables**: PivotTable and Recommended PivotTables (pivots add-on), Table. **Illustrations**: Pictures. **Charts** (charts add-on): Chart split button (column, bar, line, area, pie, doughnut, scatter, radar, combo), PivotChart (with the pivots add-on too). **Dashboard** (dashboards add-on): New Dashboard, KPI Card. **Filters**: Slicer (pivots add-on). **Links**: link form. **Notes**: note form. |
| Page Layout | **Sheet Options**: Sheet Right-to-Left. |
| Formulas | **Function Library**: Insert Function. It shows only while the store has [custom functions](/docs/features/formulas/custom-functions/). **Defined Names**: Name Manager, Define Name. **Formula Auditing**: Explain Formula. |
| Data | **Get & Transform Data**: Get Data. **Queries & Connections**: Refresh All, Queries & Connections, Edit Links. **Sort & Filter**: Sort A to Z and Sort Z to A (sort the cells in place, as Excel does), Custom Sort (Excel's Sort dialog), Sort View A to Z and Sort View Z to A (sort the view only), Filter, Clear, Reapply. **Data Tools**: Data Model, Relationships, Measures. **Outline**: Group and Ungroup rows. **Show/Hide**: Hide Rows, Unhide Rows, Hide Columns, Unhide Columns. **Export**: Export CSV, Export XLSX (with the `export` flag). |
| Review | **Notes**: New Note, Previous Note, Next Note, Show/Hide Note, Show All Notes. **Version History**: Version History, Save Version, with the history add-on. |
| View | **Window**: Freeze Panes, Freeze Top Row, Freeze First Column, Unfreeze Panes, Split (see [Split panes](/docs/features/grid/grid-methods/#split-panes)). **Zoom**: zoom out, current percent, zoom in. |

Every control reads the same `getCommandState` as your own controls would. It disables while the grid is read-only, except Split, which changes only the view.

**Insert Function** lists the grid's custom functions from the [functions add-on](/docs/features/formulas/custom-functions/), with each signature and description as the tooltip. Pick one to start `=NAME(` in the focus cell's editor, then type the arguments. Insert Function, in the ribbon and in the toolbar, appears only in a grid with custom functions. Built-in functions are offered by [formula autocomplete](/docs/features/formulas/formula-help/) as you type.

**Explain Formula** opens a side panel that describes the formula in the focus cell: its functions, their arguments, its references and its problems. See [Formula help](/docs/features/formulas/formula-help/#explain-formula).

**Manage Data Model** (its button is labeled Data Model) and **Relationships** (Data › Data Tools) open the [data model](/docs/features/analysis/data-model/) panel. Data Model appears when the workbook has a table, and Relationships when it has two. They, **Measures**, Insert › PivotTable and the contextual PivotTable Analyze and Design tabs come with the [pivots add-on](/docs/features/analysis/pivot-tables/#install-the-add-on).

**New Dashboard** (Insert › Dashboard) adds a [dashboard](/docs/features/analysis/dashboards/) sheet and shows it. On a dashboard, **PivotTable** asks for the table to analyze and adds the pivot to the first free place, **PivotChart** (Insert › Charts) charts a pivot of the dashboard, and **KPI Card** (Insert › Dashboard) shows a measure. The Dashboard group comes with the [dashboards add-on](/docs/features/analysis/dashboards/#install-the-add-on). On a worksheet, **PivotChart** shows while the active cell is in a pivot and [charts that pivot](/docs/features/analysis/charts/#charts-over-pivots). Hosts can run New Dashboard with `grid.actions.newDashboard()`; its command state is `newDashboard`.

An add-on places its group in a built-in tab right after the group it names, and that group folds just before it. The ribbon, the compact ribbon, the toolbar and the KeyTips read the same command registry, so an add-on's commands show in all of them.

**Version History** and **Save Version** (Review › Version History) appear in a grid that the history add-on applies to; see [Version history panel](/docs/features/data/persistence/#version-history-panel). The panel is a separate chunk that loads on the first command.

**Notes** (Review › Notes) has Excel's note commands: New Note, Previous Note and Next Note, which step through the workbook's notes, and Show/Hide Note and Show All Notes, which keep notes on screen beside their cells. Excel 365 lists them under one Notes dropdown; here they are buttons, so Show/Hide Note and Show All Notes show whether they are on. See [Notes](/docs/features/data/validation-protection-and-notes/#notes).

### Commands by tab and their glyphs

These commands show in the full ribbon, the compact ribbon and the toolbar. Their glyphs are on the icon sheet, so `IconOverrides` and replacement sheets can use their names.

The tabs follow Excel's order: **Page Layout** and then **Formulas** go after Insert, and **Review** goes after Data. When the ribbon is too narrow, groups fold in the order that the "Folds first to last" column of the second table below lists.

| Tab | Group | Command | Glyph | Feature |
| --- | --- | --- | --- | --- |
| Home | Styles | Conditional Formatting | <span class="sheetwrite-icon" data-icon="conditionalFormatting" aria-hidden="true"></span> `conditionalFormatting` | [Conditional formats](/docs/features/formatting/conditional-formats/#home--conditional-formatting) |
| Home | Cells | Insert › Insert Cells… | <span class="sheetwrite-icon" data-icon="insertCells" aria-hidden="true"></span> `insertCells` | Excel's keys and dialogs |
| Home | Cells | Delete › Delete Cells… | <span class="sheetwrite-icon" data-icon="deleteCells" aria-hidden="true"></span> `deleteCells` | Excel's keys and dialogs |
| Home | Cells | Format › Format Cells… | <span class="sheetwrite-icon" data-icon="formatCells" aria-hidden="true"></span> `formatCells` | Excel's keys and dialogs |
| Data | Sort & Filter | Filter | <span class="sheetwrite-icon" data-icon="filter" aria-hidden="true"></span> `filter` | AutoFilter |
| Data | Sort & Filter | Clear | <span class="sheetwrite-icon" data-icon="clearFilter" aria-hidden="true"></span> `clearFilter` | AutoFilter |
| Data | Sort & Filter | Reapply | <span class="sheetwrite-icon" data-icon="reapplyFilter" aria-hidden="true"></span> `reapplyFilter` | AutoFilter |
| Insert | Illustrations | Pictures | <span class="sheetwrite-icon" data-icon="picture" aria-hidden="true"></span> `picture` | [Pictures on the clipboard](/docs/features/grid/editing-and-clipboard/#pictures-on-the-clipboard) |
| Insert | Charts | PivotChart | <span class="sheetwrite-icon" data-icon="pivotChart" aria-hidden="true"></span> `pivotChart` | Dashboards |
| Insert | Dashboard | New Dashboard | <span class="sheetwrite-icon" data-icon="dashboard" aria-hidden="true"></span> `dashboard` | Dashboards |
| Insert | Dashboard | KPI Card | <span class="sheetwrite-icon" data-icon="kpiCard" aria-hidden="true"></span> `kpiCard` | Dashboards |
| Insert | Filters | Slicer | <span class="sheetwrite-icon" data-icon="slicer" aria-hidden="true"></span> `slicer` | Dashboards |
| Page Layout | Sheet Options | Sheet Right-to-Left | <span class="sheetwrite-icon" data-icon="sheetRightToLeft" aria-hidden="true"></span> `sheetRightToLeft` | [Right-to-left sheets](/docs/features/grid/options-and-presentation/#right-to-left-sheets) |
| Formulas | Function Library | Insert Function | <span class="sheetwrite-icon" data-icon="insertFunction" aria-hidden="true"></span> `insertFunction` | Custom functions |
| Formulas | Defined Names | Name Manager | <span class="sheetwrite-icon" data-icon="nameManager" aria-hidden="true"></span> `nameManager` | Named LAMBDAs |
| Formulas | Defined Names | Define Name | <span class="sheetwrite-icon" data-icon="defineName" aria-hidden="true"></span> `defineName` | Named LAMBDAs |
| Formulas | Formula Auditing | Explain Formula | <span class="sheetwrite-icon" data-icon="explainFormula" aria-hidden="true"></span> `explainFormula` | Formula help |
| Data | Get & Transform Data | Get Data | <span class="sheetwrite-icon" data-icon="getData" aria-hidden="true"></span> `getData` | Query layer |
| Data | Queries & Connections | Refresh All | <span class="sheetwrite-icon" data-icon="refreshAll" aria-hidden="true"></span> `refreshAll` | Query layer |
| Data | Queries & Connections | Queries & Connections | <span class="sheetwrite-icon" data-icon="queries" aria-hidden="true"></span> `queries` | Query layer |
| Data | Queries & Connections | Edit Links | <span class="sheetwrite-icon" data-icon="editLinks" aria-hidden="true"></span> `editLinks` | External workbook links; shows only for a workbook with links |
| Data | Data Tools | Data Model | <span class="sheetwrite-icon" data-icon="dataModel" aria-hidden="true"></span> `dataModel` | Data model |
| Data | Data Tools | Relationships | <span class="sheetwrite-icon" data-icon="relationships" aria-hidden="true"></span> `relationships` | Data model |
| Data | Data Tools | Measures | <span class="sheetwrite-icon" data-icon="measure" aria-hidden="true"></span> `measure` | Measures |
| Review | Notes | Previous Note | <span class="sheetwrite-icon" data-icon="previousNote" aria-hidden="true"></span> `previousNote` | Notes |
| Review | Notes | Next Note | <span class="sheetwrite-icon" data-icon="nextNote" aria-hidden="true"></span> `nextNote` | Notes |
| Review | Notes | Show/Hide Note | <span class="sheetwrite-icon" data-icon="showHideNote" aria-hidden="true"></span> `showHideNote` | Notes |
| Review | Notes | Show All Notes | <span class="sheetwrite-icon" data-icon="showAllNotes" aria-hidden="true"></span> `showAllNotes` | Notes |
| Review | Version History | Version History | <span class="sheetwrite-icon" data-icon="versionHistory" aria-hidden="true"></span> `versionHistory` | Version history |
| Review | Version History | Save Version | <span class="sheetwrite-icon" data-icon="saveVersion" aria-hidden="true"></span> `saveVersion` | Version history |

The same glyphs show outside the ribbon:

- The cell context menu shows `insertCells`, `deleteCells` and `formatCells` beside **Cells…** in its Insert and Delete submenus and beside **Format Cells…**, `insertColumns` and `deleteColumns` beside its column rows, `autoFitRowHeight` and `autoFitColumnWidth` beside **AutoFit Row Height** and **AutoFit Column Width**, `clearContents` beside **Clear Contents**, `deleteNote` beside **Delete Note** and `showHideNote` beside **Show/Hide Note**. The ribbon's Insert, Delete, Format, Clear and Freeze Panes menus show the same glyphs, and `freezeTopRow`, `freezeFirstColumn` and `unfreezePanes` beside Freeze Panes' options.
- Conditional Formatting's menu shows `highlightCellsRules`, `topBottomRules`, `dataBars`, `colorScales`, `iconSets` and `clearRules` beside its submenus, and `newRule` and `manageRules` beside New Rule… and Manage Rules…. The Data Bars, Color Scales and Icon Sets submenus show each preset's own picture instead of a glyph.
- The sheet tab menu shows `insertSheet` beside **Insert**, `renameSheet` beside **Rename**, `moveCopySheet` beside **Move or Copy…**, `tabColor` beside **Tab Color**, `hideSheet` beside **Hide** and `deleteSheet` beside **Delete**; the tab bar's **Unhide…** button shows `unhideSheet`.
- The AutoFilter dropdown shows `sortAsc`, `sortDesc` and `clearFilter` beside its sort and Clear Filter rows.
- Each AutoFilter header button draws `filterArrow`, or `filterActive` (a funnel beside the arrow) once its column is filtered. They come from the icon sheet, so a replacement sheet changes them too; a node in `IconOverrides` does not.
- The **Sort & Filter** menu's own glyph, `sortFilter`, is the sort arrow beside a funnel, so it differs from its **Filter** item.

| Tab | Group order, left to right | Folds first to last |
| --- | --- | --- |
| Insert | Rows & Columns, Tables, Illustrations, Charts, Dashboard (dashboards add-on), Filters, Links, Notes | Notes, Links, Filters, Dashboard, Illustrations, Charts, Tables, Rows & Columns |
| Page Layout | Sheet Options | Sheet Options |
| Formulas | Function Library, Defined Names, Formula Auditing | Formula Auditing, Defined Names, Function Library |
| Data | Get & Transform Data, Queries & Connections, Sort & Filter, Data Tools, Outline, Show/Hide, Export | Export, Show/Hide, Outline, Data Tools, Queries & Connections, Get & Transform Data, Sort & Filter |
| Review | Notes, Version History | Version History, Notes |

Three features add no ribbon command, because the user reaches them in cells or files that the ribbon already covers:

- Formula autocomplete and the argument guide work in the cell and formula bar editors. The formula bar's [Cancel, Enter and Insert Function buttons](/docs/features/grid/editing-and-clipboard/#formula-bar) work with the ribbon, the toolbar or neither.
- Array formula editing changes how edits inside a spill behave.
- XLSX chart import and export use Insert › Charts and Export XLSX.

### Narrow widths

At full width, a large button shows its label under its icon, as in Excel. A label of several words takes two lines, broken at a space, and the button is as wide as its longer line, so a long word such as **Relationships** widens its button and two labels never run into each other. A dropdown's arrow ends the second line: after **Panes** in **Freeze Panes**, and on a line of its own under a one-word label such as **Insert**.

As the grid narrows, the ribbon shrinks the way Excel does:

1. Large buttons become small ones, with their labels beside them.
2. Whole groups fold into one dropdown button, the group's icon and name (such as **Show/Hide**), that opens the group's commands in one column, with their labels. A button never shrinks to an icon without its label.
3. If the folded groups still do not fit, the last ones move into one **More** button at the end of the row, which lists each of them under its name. No label is ever cut off at an edge.

A folded group or **More** that holds boxes, such as the Slicer tab's **Buttons** and **Size** or Table Design's **Table Name**, lines them up as a form: each label in one column, each box in the next, all one width, under its group's name. On a phone it fills the screen under the tab's name, with a close button, instead of opening beside the button. A number box, such as a slicer's **Height** and **Width** in inches, shows its unit after the box and has Excel's spin buttons. They and the **Up** and **Down** keys move the value by Excel's step: a hundredth of an inch for a length, one for **Columns**.

Groups fold in Excel order. On Home, Editing folds first, then Cells, Number, Alignment, Clipboard, Font and Undo.

When the tabs do not fit beside the **Compact** and minimize buttons, the last ones move into a **More tabs** menu (the arrow after the tabs), so no tab is cut off. Picking a tab there selects it and brings it into the row. Arrow keys, Home and End still move to any tab. The selected tab shows its whole name where it can: when it alone does not fit, as **Page Layout** on a phone, the compact ribbon's **Shortcuts** button gives way, and **File › Options › Keyboard Shortcuts** opens the same panel. A tab that still does not fit shows its short name, such as **Table** for **Table Design**, as Excel does on a phone.

Double-click a tab, or use the arrow at the right, to hide the panel and keep only the tab row. The grid takes the space back.

### Compact ribbon

The compact ribbon shows the selected tab's commands on one row, like Excel's simplified ribbon. It uses the same live controls as the full ribbon, so a value you type in a box and the selected tab stay when you switch.

- The **Compact** button beside the tab list switches between the full and the compact layout. It is a toggle button: `aria-pressed` tells screen readers which layout is on.
- `ribbon: { mode: "compact" }` starts compact. `ribbon: { mode: "auto" }` uses compact while the ribbon is narrower than `compactWidth` (default 768 CSS pixels) and full otherwise. When the user picks a layout with the button, the ribbon keeps that layout at every width.
- Groups that do not fit on the row fold into dropdown buttons, as in the full ribbon.

```ts prelude="core" partial="requires a host and the Budget workbook shown in Full setup" title="Compact ribbon on narrow screens"
const grid = createGrid(host, {
  workbook,
  config: { ribbon: { mode: "auto", compactWidth: 900 } },
});
```

`compactWidth` must be a positive finite number. Other values throw a `SheetwriteError` with code `invalid-argument` when the grid is created or reconfigured.

### Keyboard

| Key | Effect |
| --- | --- |
| Tab | Reaches the tab row. The ribbon comes first in the grid's element, so keyboard users reach it before the cells. |
| Arrow keys | Move between tabs, and through menus and lists. In a menu, Right opens a submenu and Left goes back to its row. |
| Enter | Picks a menu or list item. |
| Escape | Returns focus to the grid. |
| Ctrl/Cmd shortcuts | Still reach the grid, for example undo. Plain keys stay in the ribbon. |

### KeyTips

As in Excel, pressing and releasing **Alt** shows KeyTips: a letter on each ribbon tab ([Keyboard shortcuts in Excel](https://support.microsoft.com/en-us/office/keyboard-shortcuts-in-excel-1798d9d5-842a-42b8-9c99-9b7213f0040f)). On a Mac, press and release **Option**, the activation key Excel for Mac offers for the same KeyTips ([Use the keyboard to work with the ribbon](https://support.microsoft.com/en-us/office/use-the-keyboard-to-work-with-the-ribbon-954cd3f7-2f77-4983-978d-c09b20e31f0e)). The ribbon loads them on the first press, so a page that never uses them downloads none of their code.

| Tab | File | Home | Insert | Page Layout | Formulas | Data | Review | View |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| KeyTip | F | H | N | P | M | A | R | W |

- A tab's letter selects the tab and shows its commands' letters, Excel's: **Alt, H, B** opens Borders, **Alt, H, O** opens Format and **Alt, H, A, C** centers the selection. A letter that starts longer KeyTips (A for AT, AM, AB, AL, AC, AR) keeps only those.
- A command with a menu opens it and shows the menu's letters: **Alt, H, D, C** deletes the selected columns. A submenu row opens its submenu the same way: **Alt, H, L, H, G** opens Conditional Formatting › Highlight Cells Rules › Greater Than….
- Escape steps back one level: from a menu to the group or tab it opened from, from the commands to the tabs, then to the grid. A click anywhere, or pressing Alt again, hides them; arrow keys, Tab and Enter hide them and keep their meaning in the ribbon.
- In a narrow window, a group that collapses into one button shows a KeyTip of its own, Z and a letter of its name (ZF for Font), and **More** shows one too. Typing it opens the group with its commands' letters, so **Alt, H, ZF, B** opens Borders. A command of a collapsed group also keeps its own letter: **Alt, H, B** opens the group and Borders at once.
- The press counts only alone, so Alt shortcuts such as **Alt+Enter** and **Alt+Down** keep working. The cell editor and other text fields keep Alt, and a touch screen shows no KeyTips.
- Commands that Excel's ribbon does not have, such as Strikethrough and Sort View, have no KeyTip. There are no Quick Access numbers: Excel hides its Quick Access Toolbar by default and keeps Undo and Redo on the Home tab ([Visual update in Office for Windows](https://techcommunity.microsoft.com/blog/microsoft_365blog/visual-update-in-office-for-windows-now-available/3016080)).

### Loading

The ribbon and the toolbar load with `import()` as their own chunk, only when a grid asks for one. A grid without a toolbar or ribbon does not download it.

- The grid reserves the toolbar's or ribbon's height while the chunk loads, so nothing moves when it arrives. For the ribbon that is the compact or the full height, chosen by its `mode` and the element's width.
- A chunk that arrives after the toolbar or ribbon was rebuilt, or after the grid was destroyed, is dropped.
- If the chunk fails to load, the grid gives the space back and shows no toolbar or ribbon. The load error is still reported as an unhandled promise rejection; your code cannot catch it.

### Ribbon outside the grid

The full spreadsheet layout shows the same ribbon. Pass `ribbon: true` (or a `RibbonConfig` object) to `createSpreadsheetShell`, or call [`createRibbon`](/docs/api/core-shell/create-ribbon/) to place it yourself:

```ts prelude="core" partial="requires a mounted grid and a ribbon host element" title="Place the ribbon yourself"
import { createRibbon } from "@sheetwrite/core/shell";

const ribbonHost = document.createElement("div");
host.before(ribbonHost);
const ribbon = createRibbon(ribbonHost, grid, {
  focusGrid: () => host.focus(),
  onHeightChange: (height) => console.log(`ribbon is ${height}px tall`),
});

// During teardown; safe to call twice.
ribbon.destroy();
```

| `RibbonOptions` field | Effect |
| --- | --- |
| `focusGrid` | Returns keyboard focus to the grid after a pick or Escape. By default the grid's element gets focus. |
| `onHeightChange` | Called with the new height after the ribbon is minimized or expanded, or changes layout. |
| `mode`, `compactWidth` | The initial layout, as in `GridConfig.ribbon`. |
| `flags` | The [command flags](#command-flags) that choose commands. By default every command shows except Export and Keyboard Shortcuts. |

The ribbon and the toolbar are sized and colored from the inputs in `@sheetwrite/core/styles/tokens.css`, such as `--sheetwrite-unit` and `--sheetwrite-accent`, and from the `--sheetwrite-widget-*`, `--sheetwrite-toolbar-*` and `--sheetwrite-menu-*` properties, so light, dark and your own themes apply. They take the compact density, `data-density="compact"`: 24 px controls at half the spacing. `Theme.accent` colors the active tab. See [Theming and CSS tokens](/docs/features/formatting/styles/#theming-and-css-tokens).

`createSpreadsheetShell` loads its toolbar or ribbon lazily too. It reserves the row height until the controls arrive. Importing `@sheetwrite/core/shell` does not load the commands.

## Toolbar

The toolbar shows the ribbon's commands on one row, in ribbon order (Home, Insert, Formulas, Data, View), with a separator between groups. Commands that do not fit move, in order, into a **More commands** button at the end of the row. It opens the remaining commands in a popup group, so every command stays reachable at any width.

```ts prelude="core" partial="requires surrounding host state" title="Toolbar flags"
createGrid(host, { workbook, config: {} });                 // toolbar with the default commands
createGrid(host, { workbook, config: { sort: false } });    // toolbar, no sort commands
createGrid(host, { workbook, config: { export: true } });   // toolbar with Export CSV and Export XLSX
createGrid(host, { workbook, config: { toolbar: false } }); // no toolbar
createGrid(host, { workbook });                             // no toolbar (config omitted)
```

| Key | Effect |
| --- | --- |
| Tab | Reaches the toolbar controls. The toolbar comes first in the grid's element. |
| Left / Right, Home / End | Move between controls. A text box keeps these keys for its caret. |
| Arrow Down | Opens a menu or split button's list, as in the ribbon. |
| Escape | Closes a popup, or returns focus to the grid. |
| Ctrl/Cmd shortcuts | Still reach the grid. |

Each command keeps its accessible name, and its tooltip adds the keyboard shortcut when one is bound (for example "Undo (Ctrl+Z)"). Every command element has a `data-command` attribute with the command ID, for your own styles and tests.

### Command flags

These `GridConfig` fields ([`CommandFlags`](/docs/api/core/command-flags/)) choose built-in commands in every renderer: the toolbar, the full ribbon and the compact ribbon. When `config` is present, every flag except `export` defaults to `true`.

| Flag | Default | Commands |
| --- | --- | --- |
| `toolbar` | `true`¹ | Master switch. `false` removes the toolbar and the ribbon. An item list replaces the default commands. |
| `undo` | `true` | Undo and Redo (also bound to Ctrl/Cmd+Z, and Ctrl/Cmd+Shift+Z or Ctrl/Cmd+Y). |
| `bold` | `true` | Bold. Underline and Strikethrough show while `bold` or `italic` is on. |
| `italic` | `true` | Italic. |
| `align` | `true` | Align Left, Center, Align Right, Top, Middle and Bottom Align, Decrease Indent, Increase Indent and Orientation. |
| `textColor` | `true` | Font Color palette. |
| `fillColor` | `true` | Fill Color palette. |
| `border` | `true` | Borders. |
| `clearFormat` | `true` | Clear (Clear All, Clear Formats, Clear Contents). |
| `merge` | `true` | Merge & Center (also Merge Cells and Unmerge Cells). |
| `sort` | `true` | Sort & Filter, Sort A to Z, Sort Z to A, Custom Sort, Sort View A to Z and Sort View Z to A. |
| `export` | `false` | Export CSV and Export XLSX, in the Data tab's Export group. |
| `ribbon` | `false` | Show the ribbon instead of the toolbar. See [Compact ribbon](#compact-ribbon). |

¹ "Default `true`" means: when you supply a `config` object at all. With no `config` there is no toolbar.

`createToolbar` from `@sheetwrite/core/shell` shows Export by default; pass `flags` to change it.

### Custom toolbar items

A custom `toolbar: ToolbarItem[]` list names built-in actions, separators, or `onClick(grid)` callbacks. Every control acts on the current selection; see [Selection and keyboard → Selection model](/docs/features/grid/selection-and-keyboard/#selection-model).

```ts prelude="core" partial="requires surrounding host state" title="Custom toolbar items"
createGrid(host, {
  workbook,
  config: {
    toolbar: [
      { action: "undo" },
      { action: "redo" },
      { action: "separator" },
      { action: "bold" },
      { title: "Clear highlights", icon: "Clear", onClick: (grid) => grid.highlightCells(null) },
    ],
  },
});
```

Built-in action names: `bold`, `italic`, `underline`, `strikethrough`, `alignLeft`, `alignCenter`, `alignRight`, `alignTop`, `alignMiddle`, `alignBottom`, `wrap`, `textColor`, `fillColor`, `border`, `clearFormat`, `merge`, `unmerge`, `sortAsc`, `sortDesc`, `filter`, `downloadCsv`, `exportXlsx`, `importXlsx`, `versionHistory`, `saveVersion`, `newDashboard`, `undo`, `redo` and `separator`. A built-in action renders the ribbon's command with that ID; `title` and `icon` replace its name and glyph in that toolbar only.

### Toolbar options from earlier releases

Every toolbar option from releases before 0.7 keeps working. These parts render differently because the toolbar uses the ribbon's commands; see the [0.7.0 release notes](/docs/releases/0.7.0/):

| Before 0.7 | Now | Use instead |
| --- | --- | --- |
| `textColor` and `fillColor` were native color inputs. | Font Color and Fill Color are palette split buttons. | The palette, or `grid.actions.setTextColor` / `setFillColor` from your own controls. |
| `border` toggled all borders. | Borders is a split button: the face adds a bottom border and the menu has every preset. | Pick "All Borders" from the menu, or call `grid.actions.setBorders("all")`. |
| `clearFormat` was one button. | The default toolbar shows the Clear menu. A custom item `{ action: "clearFormat" }` is still one Clear Formats button. | Pick "Clear Formats", or name the action in a custom list. |
| `merge` and `unmerge` were two buttons. | The default toolbar shows one Merge & Center menu. Custom items `merge` and `unmerge` are still one-click buttons. | Pick "Merge Cells" or "Unmerge Cells", or name the actions in a custom list. |
| Controls had `.sheetwrite-tb-<action>` classes. | Controls use the ribbon's classes. | Select `[data-command="<id>"]`. |
| The toolbar mounted synchronously with the grid and the shell. | The grid's toolbar and the `createSpreadsheetShell` toolbar load with their own chunk, with their height reserved. `createToolbar` still mounts at once. | Wait for the toolbar before you query its elements. |
| A ribbon chunk that failed to load fell back to the flat toolbar. | The toolbar shares that chunk, so the grid shows neither. | Handle the reported load error. `createSpreadsheetShell` still falls back to its toolbar. |

### Export buttons

- The export flag always enables CSV. The XLSX button requires an explicit optional installation and `initSheetwrite({ addons: [xlsxAddon()] })` before use. The framework packages do not install an XLSX backend.
- Direct `grid.exportXlsx(...)` calls reject on failure.
- Built-in toolbar and context-menu actions show an alert and emit one `export-error` event for CSV or XLSX failures.
- `grid.actions.exportXlsx()` returns a promise that does not reject.
- Built-in buttons show a busy state and ignore repeated starts while their command is pending.

## Command state for your own controls

Your own toolbar or buttons can call `grid.actions`, so they need no selection or undo logic of their own. Query one command with `grid.getCommandState(name)`, or subscribe to the complete snapshot through `command-state-change` (`onCommandStateChange` in React and Svelte, `@command-state-change` in Vue):

```ts prelude="core" partial="requires host toolbar elements" title="Accessible host toolbar"
const update = (bold: GridCommandState, undo: GridCommandState) => {
  undoButton.disabled = undo.disabled;
  boldButton.disabled = bold.disabled;
  boldButton.setAttribute(
    "aria-pressed",
    bold.activity === "mixed" ? "mixed" : String(bold.activity === "active"),
  );
};

update(grid.getCommandState("bold"), grid.getCommandState("undo"));
const stop = grid.on("command-state-change", ({ states }) => {
  update(states.bold, states.undo);
});

boldButton.addEventListener("click", () => grid.actions.toggleBold());
undoButton.addEventListener("click", () => grid.actions.undo());

// Run during host teardown.
stop();
```

| `GridCommandState` field | Meaning |
| --- | --- |
| `disabled` | Accounts for read-only mode, empty selections, and undo/redo history. |
| `activity` | `"inactive"`, `"active"` or `"mixed"` across the current selection, for formatting commands. |

The built-in toolbar and ribbon use the same command state, with native `disabled` and `aria-pressed="mixed"`.

## Feature flags

These `GridConfig` fields enable behavior outside the toolbar row:

| Field | Type | Default | Effect |
| --- | --- | --- | --- |
| `find` | `boolean` | `true` | The built-in find bar (Ctrl+F, or Ctrl+H for Replace): match count, Previous, Next, Find all, Replace and Options. See [Search](/docs/features/grid/search/). |
| `autoComplete` | `boolean` | `true` | Excel's AutoComplete for cell values: typing a text entry completes it from the column. `false` turns it off. See [AutoComplete](/docs/features/grid/editing-and-clipboard/#autocomplete). |
| `contextMenu` | `boolean \| ContextMenuItems` | `true` | Built-in right-click menu, disabled menu, static readonly rows, or a context-aware row factory. See [Context menu](/docs/features/grid/context-menu/). |
| `icons` | `IconOverrides` | `undefined` | Built-in command glyph overrides, in the toolbar, ribbon, ribbon menus, context menu, sheet tab menu and Unhide button, and AutoFilter dropdown. Strings render as text; a DOM `Node` or `() => Node` supports SVG/HTML without `innerHTML`. |
| `tabs` | `boolean` | `true` | Bottom sheet-tab bar for multi-sheet workbooks. The add button (+) adds an empty sheet after the active one, named as Excel names it (`Sheet4` beside three sheets); Shift+F11 adds one before it. A right-click on a tab, or its options button, opens Excel's sheet menu: Insert, Rename, Move or Copy…, Tab Color, Hide and Delete. As in Excel, Delete (or the Delete key on a tab) asks before it deletes a sheet that holds data. When the tabs do not fit, scroll arrows show at the bar's edges, as in Excel: each moves by a sheet, and a right-click, a long press or the context menu key (Shift+F10) on either lists every sheet to choose from. As in Excel, no part of an inactive tab shows beside the leading arrow: the arrow covers what it leaves of the tab it cuts. The active tab always shows whole between the arrows: a name too long for the room ends in an ellipsis, beside its options button. |
| `keyboard` | `boolean \| KeyboardOptions \| function` | `true` | Built-in key bindings. See [Selection and keyboard → Keyboard navigation](/docs/features/grid/selection-and-keyboard/#keyboard-navigation). |

Undo, redo and find are keyboard-driven and work without the toolbar: **Ctrl+Z** undoes the last edit, **Ctrl+Shift+Z** or **Ctrl+Y** redoes it (Cmd on a Mac), and **Ctrl+F** opens the find bar (unless `find: false`).

## Styles

The toolbar and the ribbon need `@sheetwrite/core/styles/ribbon.css`, and `@sheetwrite/core/styles/icons.css` for their built-in icons. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

## Edge cases and limits

- A custom `toolbar: [...]` item list still renders the toolbar, even with `ribbon: true`.
- `toolbar: false` removes both the toolbar and the ribbon.
- Command-state aggregation is bounded. Very large selections conservatively report `mixed` instead of forcing an unbounded cell walk.
- `grid.setConfig(config)` changes the built-in toolbar, ribbon and menus without replacing the grid or clearing the selection and undo history.

## See also

- [Context menu](/docs/features/grid/context-menu/)
- [Search](/docs/features/grid/search/)
- [Grid methods](/docs/features/grid/grid-methods/)
- [Styles and themes → Widget and context-menu styling](/docs/features/formatting/styles/#widget-and-context-menu-styling)
- API reference: [`GridConfig`](/docs/api/core/grid-config/), [`GridActions`](/docs/api/core/grid-actions/), [`GridCommandState`](/docs/api/core/grid-command-state/) and [`createRibbon`](/docs/api/core-shell/create-ribbon/)
