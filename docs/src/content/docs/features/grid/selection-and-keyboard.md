---
title: Selection and keyboard
description: Read and set the selection, navigate with the keyboard, and rebind or add shortcuts.
order: 30
icon: keyboard
---

The grid selects cells with the mouse, the keyboard, or code, and runs Excel's keyboard shortcuts when it has focus.

```ts prelude="core" partial="requires the grid from Full setup" title="Select A1 and follow the selection"
grid.on("selection", (e) => console.log(e.selection));
grid.setSelection({ kind: "cell", addr: { sheet: "sheet1", row: 0, col: 0 } });
console.log(grid.getSelection()); // { kind: "cell", addr: { sheet: "sheet1", row: 0, col: 0 } }
```

<div class="sw-grid-result" data-selected="A1" data-caption="Result: A1 is selected, outlined as the active cell.">

| 10 | 30 |
| --- | --- |
| 20 | 40 |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Select a cell and follow the selection"
import { createGrid, initSheetwrite, type ColumnarData, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [{
    id: "sheet1",
    name: "Sheet1",
    rowCount: 2,
    columns: [
      { key: "a", header: "A", type: "number", width: 120 },
      { key: "b", header: "B", type: "number", width: 120 },
    ],
  }],
};
const data: ColumnarData = {
  rowCount: 2,
  columns: { a: new Float64Array([10, 20]), b: new Float64Array([30, 40]) },
};

await initSheetwrite();
const grid = createGrid(host, { workbook, data });
grid.on("selection", (e) => console.log(e.selection));
grid.setSelection({ kind: "cell", addr: { sheet: "sheet1", row: 0, col: 0 } });
console.log(grid.getSelection()); // { kind: "cell", addr: { sheet: "sheet1", row: 0, col: 0 } }

// Later, clear the selection:
grid.setSelection(null);
```

</details>

The `selection` listener runs for each change. `getSelection()` returns the current selection, or `null` when nothing is selected. Call `grid.setSelection(null)` to clear it.

The grid makes its element focusable (`tabindex="0"`) so that it receives keyboard events.

[Try it live → Spreadsheet showcase](/showcases/spreadsheet/)

## Selection model

A `Selection` is one of five shapes:

```ts prelude="core" partial="type shape only" title="Selection shapes"
type Selection =
  | { kind: "cell"; addr: CellAddress }
  | { kind: "range"; range: Range; active?: CellAddress }
  | { kind: "row"; sheet: SheetId; row: number; active?: CellAddress }
  | { kind: "column"; sheet: SheetId; col: number; active?: CellAddress }
  | { kind: "multi"; ranges: Range[]; active?: CellAddress };
```

As in Excel, a grid always has an active cell. Each sheet opens on the one it was saved with (`Sheet.activeCell`, read from a snapshot or from an XLSX file's `<selection activeCell>`), else on its top-left cell, so commands that need a selection work at once. Opening the grid does not take the page's focus, and a host's `setSelection` replaces this start. The active cell is view state, as Excel's per-window sheet view is: moving it is no document change, so it makes no undo step and no collaborator sees it. A save writes each sheet's current active cell: `grid.exportSnapshot()` and an XLSX export of the grid.

How the primary mouse button makes a selection:

| Gesture | Result |
| --- | --- |
| Click a cell | Select that cell. |
| Drag across cells | Extend to a **range**. The cell where the drag started stays active. |
| Shift-click | Extend the range from the current anchor. |
| Ctrl/Cmd-click | Add a region. This makes a **multi** selection. |
| Click a column letter (top header) | Select that **column** (Shift extends; Ctrl/Cmd adds; a drag across letters extends). |
| Click a row number (left header) | Select that **row** (Shift extends; Ctrl/Cmd adds; a drag across numbers extends). |

For touch gestures, see [Touch](/docs/features/grid/touch/).

## Keyboard navigation

When the grid has focus and is not editing, the keys follow Excel's defaults. The **active cell** is where typing edits; extending a selection keeps it, and `getSelection()` reports it as `active` when it is not the range's first cell.

| Key | Action |
| --- | --- |
| Arrow keys | Move the active cell one cell. On a [right-to-left sheet](/docs/features/grid/options-and-presentation/#right-to-left-sheets) Right Arrow and Left Arrow move toward the screen side they name, so Right Arrow goes from B1 to A1. |
| Ctrl/Cmd + Arrow | Jump to the edge of the data region, or to the sheet edge. |
| End, then an arrow key | Jump like Ctrl/Cmd + Arrow (End mode). |
| Page Up / Page Down | Move by a viewport of rows. |
| Home | Move to the first column of the row. |
| Ctrl/Cmd + Home | Move to A1. |
| Ctrl/Cmd + End | Move to the last used cell: the cell where the lowest used row meets the rightmost used column. |
| Shift + any of the above | Extend the selection from its moving corner; the active cell stays. |
| Enter / Shift + Enter | Move the active cell down / up. Inside a selected range it moves within the range. After a run of Tab moves, Enter goes to the next row in the column where the run started, as in Excel. |
| Tab / Shift + Tab | Move the active cell right / left, within a selected range. |
| F6 / Shift + F6 | Move the focus to the next / previous part of the window, as Excel does. In the full spreadsheet layout (`createSpreadsheetShell`) the parts are the ribbon or toolbar, the formula bar, the sheet, the sheet tabs and the status bar, in a cycle. A grid on its own moves the focus out to the page's next / previous control. |
| Escape, then Tab / Shift + Tab | Leave the grid for the page's next / previous control. |
| Ctrl/Cmd + Space / Shift + Space | Select the active cell's column / row. |
| Ctrl/Cmd + A | Select the current region around the active cell; press again for the whole sheet. |
| F2 | Edit the active cell, with the caret at the end. |
| Shift + F3 | Open [Insert Function](/docs/features/grid/editing-and-clipboard/#insert-function), also during an edit. |
| Ctrl + Shift + U | Expand the formula bar to several lines, or make it one line again. |
| Alt + Down | Open the filter dropdown of an AutoFilter header cell, the list of a cell with a list validation rule, or else [Pick From Drop-down List](/docs/features/grid/editing-and-clipboard/#pick-from-drop-down-list). |
| Delete | Clear the values of the selected cells. Their formats stay, as in Excel. |
| Backspace | Clear the active cell and start editing it; Escape restores it. |
| A printable character | Start editing the active cell, replacing its content. A text entry may be completed from the column ([AutoComplete](/docs/features/grid/editing-and-clipboard/#autocomplete)). |
| Ctrl/Cmd + C / X / V | Copy / cut / paste. |
| Ctrl/Cmd + Z | Undo the last edit. |
| Ctrl/Cmd + Shift + Z (or Ctrl/Cmd + Y) | Redo. |
| Ctrl/Cmd + F | Open the find bar (when `config.find` is not `false`). |
| Ctrl + Page Down / Ctrl + Page Up | Move to the next / previous visible sheet. Browsers keep these keys for their own tabs, so Ctrl + Alt + Page Down / Page Up, Excel for the web's keys, do the same. |
| Shift + F11 | Insert an empty sheet before the active one and make it active, as Excel does. |
| Ctrl/Cmd + Shift + L | Turn the AutoFilter on for the current range, or off. |
| Ctrl + L / Ctrl + T (Ctrl + T / Cmd + T on a Mac) | Open Create Table over the current region, as Insert › Table does. Chrome, Edge and Firefox keep Ctrl + T and Cmd + T for a new tab, so Ctrl + L, Excel for the web's key, is the one that reaches the grid there; WebKit browsers keep both Ctrl + T and Ctrl + L on Linux. |
| Ctrl/Cmd + 1 | Open Format Cells: Number, Alignment, Font, Border and Fill. |
| Ctrl/Cmd + Shift + ~ | Apply the General number format. |
| Ctrl/Cmd + Shift + ! | Apply the Number format, `#,##0.00`. |
| Ctrl/Cmd + Shift + @ | Apply the Time format, `h:mm AM/PM`. |
| Ctrl/Cmd + Shift + # | Apply the Date format, `d-mmm-yy`. |
| Ctrl/Cmd + Shift + $ | Apply the Currency format, `$#,##0.00_);($#,##0.00)`. |
| Ctrl/Cmd + Shift + % | Apply the Percentage format, `0%`. |
| Ctrl/Cmd + Shift + ^ | Apply the Scientific format, `0.00E+00`. |
| Ctrl/Cmd + 9 / Ctrl/Cmd + Shift + 9 | Hide the selected rows / show the hidden rows inside the selection. |
| Ctrl/Cmd + 0 / Ctrl/Cmd + Shift + 0 | Hide the selected columns / show the hidden columns inside the selection. |
| Alt + Shift + Up / Down | [Move the selected rows](/docs/features/grid/resize-merge-and-fill/#moving-rows-and-columns) up / down past the next shown row. Moving columns has no default key, because Excel uses Alt + Shift + Left / Right for grouping. |
| Ctrl/Cmd + + (Ctrl/Cmd + Shift + = or the keypad +) / Ctrl/Cmd + - | Insert / delete. Whole selected rows or columns are inserted above or left, or deleted, at once. For any other range a dialog asks, as Excel's does: Shift cells right or down (left or up on delete), Entire row or Entire column. It starts on Shift cells down (up) for a wide range and Shift cells right (left) for a tall one. Shifting moves the cells after the range in its columns (rows), with their formats, notes, links and merged cells, and formulas that refer to them follow, as they do for inserted and deleted rows; a reference to a deleted cell becomes `#REF!`. An insert that would push cells that are not blank off the sheet does nothing and says so. |

The keys inside the inline editor are on [Editing and clipboard](/docs/features/grid/editing-and-clipboard/#inline-editing).

From code, `grid.actions.insertCells()` and `grid.actions.deleteCells()` insert or delete before they return, without a dialog, as Excel's `Range.Insert` and `Range.Delete` do in a macro. For a range that is neither whole rows nor whole columns, `{ entire: "row" }` or `{ entire: "column" }` chooses; without it, a range at least as wide as it is tall takes entire rows and a taller one entire columns, the choice Excel's dialog starts on. `{ ask: true }` opens the dialog, as the keys do.

In a dialog the grid opens, such as the merge warning, Tab and Shift + Tab move between its controls and stay inside it, Enter chooses the primary button (**Merge** in the merge warning), and Escape cancels. The grid has focus again when the dialog closes.

## Rebind an action

Use `config.keyboard.bindings` to replace the keys for one action. Omitted actions keep their defaults. Use `null` to remove an action's keys, or an array for multiple bindings. These bindings apply when the grid has focus and is not editing.

To let users change the keys themselves, turn on the [Keyboard shortcuts panel](/docs/features/grid/keyboard-shortcuts/) and store the bindings it emits.

```ts prelude="core" partial="requires surrounding host state" title="Rebind copy and keep its menu label in sync"
grid.setConfig({
  keyboard: {
    bindings: {
      copy: "Mod+Shift+C",
      find: { key: "f", mod: true },
      replace: null,
    },
  },
  contextMenu: [
    { action: "copy", label: "Copy value", shortcut: "copy" },
  ],
});
```

The Copy label is `⌘⇧C` on macOS and `Ctrl+Shift+C` elsewhere. Its original Mod+C binding no longer runs Copy. Menu actions use their bound shortcut by default; `shortcut: "copy"` lets a custom item use the same label. Built-in toolbar titles and `grid.getShortcutLabel("copy")` use the same keymap.

### Write a key combination

Write a key combination as a string or as an object:

- A string lists modifiers and then one key: `"Mod+Shift+K"`, `"Ctrl+Alt+Delete"`. The modifiers are `Mod`, `Ctrl`, `Meta`, `Alt` and `Shift`, in any order.
- An object names the key and its modifiers: `{ key: "k", mod: true, shift: true }`. Use the object form for a key without modifiers, for example `{ key: "F2" }`.

`Mod` shows as Command on macOS and as Control on other systems. It accepts either key, so the same shortcut works with a Mac keyboard and a PC keyboard. `Ctrl` and `Meta` are always exactly the Control and Command (or Windows) keys, so `"Ctrl+J"` is Control+J on a Mac too. Shift and Alt must match exactly.

Name the key as printed without Shift: `"Mod+Shift+1"` and `"Mod+Shift+/"` run when the user presses Shift with the 1 or / key, although the browser reports `!` and `?` for those presses. Letters and digits keep their meaning on other keyboard layouts.

## Add a shortcut for your own command

Give a context-menu item a `shortcut` and an `onClick`. The grid then runs `onClick` when the grid has focus and the user presses that combination, with the focused cell as the cell argument. A combination with `Mod`, `Ctrl` or `Meta` also works while the inline editor is open. A hidden or disabled item does not run.

```ts prelude="core" partial="requires surrounding host state" title="A custom command with its own shortcut"
grid.setConfig({
  contextMenu: [
    {
      id: "open-record",
      label: "Open record",
      shortcut: "Mod+Shift+O",
      onClick: (_grid, cell) => {
        if (cell) console.log("open record for row", cell.row);
      },
    },
  ],
});
```

Pressing Mod+Shift+O logs the focused cell's row.

## Pick rows with checkboxes

Set `rowSelection: true` to put a checkbox before each row number, for picking records to act on (delete, export, send). The checks are view state apart from the cell selection: clicking a cell keeps them, and they make no undo step.

```ts prelude="core" partial="requires the host and workbook from Full setup" title="Pick rows and read them back"
const grid = createGrid(host, { workbook, rowSelection: true });
grid.on("row-selection-change", (e) => console.log(e.rows, e.added, e.removed));
grid.setSelectedRows([2, 5]);
console.log(grid.getSelectedRows()); // [2, 5]
```

- **Rows are sheet rows.** A check stays on its record through a sort, a filter, hidden rows, and rows inserted or deleted above it, and undo puts it back. A deleted row's check goes with it.
- **The corner box** checks every row, or clears them when some or all are checked. Right-click it (or press Shift+F10 on it) for **Select visible rows**, **Select all rows** and **Clear selection**; **Select visible rows** shows while a filter or hidden rows leave some rows out. `rowSelection: { selectAll: "all" }` makes the corner box check hidden rows too; the default, `"visible"`, checks only the rows the view shows, as Excel's Select Visible Cells does.
- **An AutoFilter's header row** has no checkbox, and select-all skips it.
- **On a touch screen** the whole row header is the target, so a tap anywhere on a row's number checks it.
- **With the keyboard**, Left from the first column moves onto the active row's checkbox. Up and Down move between checkboxes and up to the corner box, Space or Enter toggles, and Right, Tab or Escape go back to the cells. A screen reader names each checkbox "Select row N" and reads its state.
- **Paged and lazy data** need no loaded rows: select-all on a million rows stores one flag and its exceptions.

| Method | Effect |
| --- | --- |
| `getSelectedRows(sheet?)` | The checked sheet rows, ascending. |
| `setSelectedRows(rows, sheet?)` | Check exactly these sheet rows. |
| `selectAllRows({ visibleOnly? })` | Check the visible rows, or every row with `visibleOnly: false`; the `selectAll` option sets the default. |
| `clearRowSelection()` | Uncheck every row on the active sheet. |

## Options

| `config.keyboard` value | Effect |
| --- | --- |
| `true` (default) | The stock bindings in the table above. |
| `{ bindings }` | Replace the keys of the named actions. Omitted actions keep their defaults; `null` removes an action's keys. |
| `false` | Turn off all built-in keys. Your code handles every key. |
| `(e, grid) => boolean` | Intercept each keydown before the defaults. Return `true` to consume the key, or `false` to let the built-in handler continue. |

The actions you can rebind are `copy`, `cut`, `paste`, `pasteValues`, `pasteSpecial` (Ctrl/Cmd + Alt + V, and Ctrl + Cmd + V on a Mac), `undo`, `redo`, `find`, `replace`, `clearContents`, `editNote`, `insertFunction` (Shift + F3), `bold` (Ctrl/Cmd + B or 2), `italic` (Ctrl/Cmd + I or 3), `underline` (Ctrl/Cmd + U or 4), `strikethrough` (Ctrl/Cmd + 5), `insertDate` (Ctrl/Cmd + ;), `insertTime` (Ctrl/Cmd + Shift + ;), `selectAll` (Ctrl/Cmd + A), `fillDown` (Ctrl/Cmd + D), `fillRight` (Ctrl/Cmd + R), `toggleFilter` (Ctrl/Cmd + Shift + L), `formatCells` (Ctrl/Cmd + 1), `formatGeneral`, `formatNumber`, `formatTime`, `formatDate`, `formatCurrency`, `formatPercent` and `formatScientific` (Ctrl/Cmd + Shift + ~, 1 to 6), `hideRows` and `unhideRows` (Ctrl/Cmd + 9, with Shift), `hideColumns` and `unhideColumns` (Ctrl/Cmd + 0, with Shift), `moveRowUp` and `moveRowDown` (Alt + Shift + Up or Down), `moveColumnLeft` and `moveColumnRight` (no default keys), `insertCells` (Ctrl/Cmd + Shift + = or Ctrl/Cmd and the keypad +), `deleteCells` (Ctrl/Cmd + -), `nextSheet` (Ctrl + Page Down, or with Alt), `previousSheet` (Ctrl + Page Up, or with Alt) and `insertSheet` (Shift + F11). See [KeyboardOptions](/docs/api/core/keyboard-options/) and [KeyShortcut](/docs/api/core/key-shortcut/).

## Edge cases and limits

- Only the pointer that began a drag can change it. Switching sheets, changing sheet structure or the sorted/filtered view, or losing pointer capture ends the gesture. A later pointer release cannot apply it to a different sheet or view.
- If two commands use the same combination, `createGrid` and `setConfig` throw a `SheetwriteError` with code `shortcut-conflict`, and `setConfig` keeps the previous configuration.
- A malformed combination throws code `invalid-shortcut`.
- `readOnly: true` keeps navigation and selection, but turns off the keys that change cells.

## See also

- [Editing and clipboard](/docs/features/grid/editing-and-clipboard/)
- [Resize, merge and fill](/docs/features/grid/resize-merge-and-fill/)
- [Status bar](/docs/features/grid/status-bar/): totals for the selected cells
- [Context menu](/docs/features/grid/context-menu/)
- [`Grid` API](/docs/api/core/grid/)
