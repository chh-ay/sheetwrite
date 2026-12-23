---
title: Context menu
description: Configure the built-in right-click menu, build your own menu, and draw temporary highlights.
order: 90
icon: context-menu
---

`GridConfig.contextMenu` turns the built-in right-click menu on or off, or replaces its rows with a static list or a context-aware factory.

```ts prelude="core" partial="requires the grid and contextMenu from Full setup below" title="Install a context-aware menu"
grid.setConfig({ contextMenu });
// Right-click a cell, then choose Inspect cell to log its stored value.
```

<div class="sw-grid-result" data-selected="A1">

| Ada |
| --- |

<div class="sw-mini-menu" aria-label="Context menu preview">
  <div><span><span class="sheetwrite-icon" data-icon="copy" aria-hidden="true"></span> Copy value</span><kbd>Ctrl+C</kbd></div>
  <hr />
  <div><span>Inspect cell</span></div>
  <div><span>Download CSV</span></div>
</div>

<figcaption>Result: right-clicking Ada opens these three menu rows, with a separator after Copy value. This static preview shows the Windows and Linux copy shortcut.</figcaption>

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Context-aware bundled menu"
import { createGrid, initSheetwrite, type ContextMenuItems, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "people",
  sheets: [{ id: "people", name: "People", rowCount: 1, columns: [{ key: "name", header: "Name", type: "text", width: 160 }] }],
};

const contextMenu: ContextMenuItems = (context) => [
  { id: "copy", action: "copy", label: "Copy value", shortcut: "copy" },
  { action: "separator" },
  {
    id: "inspect",
    label: "Inspect cell",
    visible: context.cell !== null,
    disabled: ({ cell }) => cell === null,
    onClick(grid, cell) {
      if (cell !== null) console.log(grid.store.getCell(cell));
    },
  },
  { action: "downloadCsv", label: "Download CSV" },
];

await initSheetwrite();
const grid = createGrid(host, {
  workbook,
  data: { rowCount: 1, columns: { name: ["Ada"] } },
  config: { contextMenu },
});

// Tear down when the page goes away.
window.addEventListener("pagehide", () => grid.destroy());
```

</details>

A right-click on a cell shows three rows: **Copy value**, **Inspect cell** and **Download CSV**. When the pointer resolves no cell, **Inspect cell** is hidden.

## How the bundled menu works

On a right-click, Sheetwrite prevents the browser menu, hit-tests the pointer, and selects the resolved cell. Then it evaluates each item's `visible` and `disabled` policy.

On a desktop, a submenu opens beside the row that opened it. On a phone-width screen (up to 600 px at the default font size) or a touch screen, it opens in the menu's place instead, under a **‹ Back** row that returns to the menu. The keys are the same on both: Right or Enter opens a submenu, and Left or Escape goes back.

## Menu items

`ContextMenuItems` is either a `readonly ContextMenuItem[]` or a factory evaluated for each `ContextMenuContext`.

| `contextMenu` value | Result |
| --- | --- |
| `true` (default) | The default menu. |
| `false` | No bundled menu. |
| `readonly ContextMenuItem[]` | Static readonly rows. |
| `(context) => ContextMenuItem[]` | Rows built for each right-click context. |

| Item field | Meaning |
| --- | --- |
| `id` | Stable row id. |
| `action` | A built-in action name (below). |
| `label` | Visible text. |
| `shortcut` | Shortcut hint. |
| `visible` / `disabled` | A boolean, or a predicate that receives the lean `ContextMenuContext`. |
| `onClick(grid, cell)` | Your callback. It overrides `action`. |
| `icon` | Glyph before the label. Built-in actions have one. |
| `items` | Rows of a submenu. The row opens the submenu and runs nothing itself. |
| `inline` | Shows `items` as a row of icon buttons inside this row, like Excel's Paste Options row, in place of a submenu. |

The lean `ContextMenuContext` carries only `cell`, `clientX`, and `clientY`.

The built-in action names are:

| Clipboard/content | Cells | Rows | Columns | View/export |
| --- | --- | --- | --- | --- |
| `cut`, `copy`, `paste`, `pasteValues`, `pasteFormulas`, `pasteFormatting`, `pasteTranspose`, `pasteLink`, `pasteVisibleRows`, `pasteSpecial`, `clearContents`, `pickFromList`, `editNote`, `deleteNote`, `showHideNote` | `insertCells`, `deleteCells`, `formatCells` | `insertRowAbove`, `insertRowBelow`, `deleteRow`, `moveRowUp`, `moveRowDown`, `hideRow`, `showAllRows`, `autoFitRow` | `insertColumnLeft`, `insertColumnRight`, `deleteColumn`, `moveColumnLeft`, `moveColumnRight`, `hideColumn`, `showAllColumns`, `autoFitColumn`, `sortAscending`, `sortDescending`, `sortViewAscending`, `sortViewDescending` | `clearFilter`, `filterBySelection`, `reapplyFilter`, `merge`, `unmerge`, `pivotFields`, `downloadCsv`, `exportXlsx` |

`separator` draws a line between groups.

The default menu has these groups, in this order:

- Cut, Copy, the Paste Options row (Paste, Values, Formulas, Transpose, Formatting, Paste Link, and Paste into visible rows only after a paste over hidden rows), and **Paste Special…**
- Insert and Delete submenus (Cells…, which opens Excel's Insert or Delete dialog, rows and columns), and **Clear Contents**.
- Row and Column submenus: **Hide**, **Unhide** and **AutoFit Row Height** or **AutoFit Column Width**, then **Move Up** and **Move Down** or **Move Left** and **Move Right**. The Column submenu also sorts in place and sorts the view.
- A Filter submenu: filter by the selected cell's value, reapply, and clear the column's filter.
- A Merge submenu, **Format Cells…** and **Pick From Drop-down List…**
- **Show Field List**, which opens the PivotTable Fields panel, in a pivot table only.
- **Open Hyperlink** on an active cell with a link, as in Excel. It follows the link as Ctrl+click on it does (Cmd+click on macOS), after `hyperlink-activate`, and is left out when `hyperlinkActivation` is `"disabled"`.
- **New Note**, or **Edit Note**, **Delete Note** and **Show/Hide Note** on a cell that has a note, as in Excel.

On a touch screen, a tap on the active cell opens the default menu as Excel mobile's action bar: one row of Cut, Copy, Paste, Clear, Fill, Insert, Delete and the note command by the selection, and More for the rest, with no keyboard shortcuts. iOS opens no menu on a long press. A static list or a factory opens as a menu. See [The action bar](/docs/features/grid/touch/#the-action-bar).

`downloadCsv` and `exportXlsx` are not in the default menu, but you can use them in a custom list. XLSX also needs `xlsxAddon()` from `@sheetwrite/xlsx` in `initSheetwrite({ addons })`.

## Your own menu

To draw a menu entirely your own, set `contextMenu: false` and listen for the DOM `contextmenu` event on the grid's element. `grid.getCellAtPoint(event.clientX, event.clientY)` tells you which cell is under the pointer. Your code then calls `preventDefault`, changes the selection, places and closes the menu, and calls `grid.actions`. Sheetwrite does not dictate how you handle the event:

```ts prelude="core" partial="requires host menu state" title="Your own context menu"
host.addEventListener("contextmenu", (event) => {
  event.preventDefault();
  const cell = grid.getCellAtPoint(event.clientX, event.clientY);
  if (cell !== null) grid.setSelection({ kind: "cell", addr: cell });
  host.dispatchEvent(
    new CustomEvent("sheetwrite:context-menu", {
      detail: { cell, x: event.clientX, y: event.clientY, actions: grid.actions },
    }),
  );
});
```

## Temporary highlights

`grid.highlightCells(ranges, color?)` draws an overlay, not a document edit. Pass `null` to clear all temporary highlights. `color` overrides the theme highlight color; a range can also carry its own `color`.

```ts prelude="core" partial="requires surrounding host state" title="Highlight, then clear"
const sheet = grid.getActiveSheet();
grid.highlightCells(
  [{ sheet, start: { row: 0, col: 0 }, end: { row: 2, col: 1 } }],
  "#ffe08a",
);
// later
grid.highlightCells(null);
```

- Undo does not clear a highlight.
- Choose a distinct overlay color, so users can tell it from selection and cell formatting.
- Use `grid.styleRange` when a fill must be saved and undoable.

## Styles

The menu needs `@sheetwrite/core/styles/context-menu.css`, and `@sheetwrite/core/styles/icons.css` for its built-in icons. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

## Edge cases and limits

- Hidden separators are normalized.
- Disabled rows cannot invoke actions.
- Built-in export actions show an alert and emit one `export-error` event on failure.

## See also

- [Toolbar and ribbon → Feature flags](/docs/features/grid/toolbar-and-ribbon/#feature-flags)
- [Styles and themes → Widget and context-menu styling](/docs/features/formatting/styles/#widget-and-context-menu-styling) for the bundled menu CSS hooks
- API reference: [`ContextMenuContext`](/docs/api/core/context-menu-context/), [`ContextMenuItems`](/docs/api/core/context-menu-items/), [`ContextMenuItem`](/docs/api/core/context-menu-item/), and [`Grid.getCellAtPoint`](/docs/api/core/grid/#grid-get-cell-at-point)
