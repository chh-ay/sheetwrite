---
title: Touch
description: "How the Sheetwrite grid turns taps and drags from touch, pen and mouse into scrolling, selection, resizing and fill, and its gesture limits."
order: 130
icon: touch
---

The grid reads all input through Pointer Events, so mouse, touch, and pen share one code path, and a plain drag on touch scrolls the page natively.

```ts prelude="core" partial="requires the grid from Full setup" title="Follow taps and double-taps"
grid.on("selection", (e) => console.log("tap selected", e.selection));
grid.on("edit-begin", (e) => console.log("double-tap edits", e));
// On a touch screen, tap A1 to select it; double-tap to edit.
```

<div class="sw-grid-result" data-selected="A1" data-caption="Result: tapping A1 selects its value, 10, and logs tap selected. This static figure does not accept taps or drags.">

| 10 | 30 |
| --- | --- |
| 20 | 40 |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Follow taps and double-taps"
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
grid.on("selection", (e) => console.log("tap selected", e.selection));
grid.on("edit-begin", (e) => console.log("double-tap edits", e));
```

</details>

On a touch screen, a tap on a cell logs `tap selected`. A double-tap on a cell logs `double-tap edits`. A drag across plain cells logs nothing, because it scrolls.

## Touch gestures

For `pointerType: "touch"` the policy is:

| Gesture | Behavior |
| --- | --- |
| Tap on a cell | Select the cell (same as a click). |
| Tap on a column header | Select the column. |
| Drag starting on a plain cell | **Native scroll**. The grid neither captures the pointer nor calls `preventDefault`. |
| Drag starting on the fill handle | Drag-to-fill (pointer captured). On a touch screen the handle is a round grip, and a finger within 22 px of it grabs it; a tap there that drags no fill selects the tapped cell. |
| Drag starting on a row/column resize boundary | Resize (pointer captured). A tap there selects the row or column. |
| Drag starting on a freeze bar | Freeze up to where it is dropped (pointer captured). The bar takes a finger on its line and 12 px past it; a tap there selects the row or column. |
| Drag starting on the border of a multi-cell selection (±6px band) | Extend the selection (pointer captured). |
| Double-tap on a cell | Begin editing (the browser's synthesized `dblclick`). |
| Tap on the active cell | Open the cell menu as Excel mobile's action bar, once the double-tap window (300 ms) has passed. As in Excel for iPad, where a tap opens a cell's Edit menu ([Excel for iPad touch guide](https://support.microsoft.com/en-us/excel/excel-for-ipad-touch-guide)). |
| Tap on a selected chart | Open the chart's menu: **Edit chart** and **Delete chart**. |
| Tap on a selected picture | Open the picture's menu as an action bar beside the picture, as a cell's menu: **Cut**, **Copy**, **Paste**, **Bring to Front**, **Send to Back**, **Edit Alt Text…** and **Delete Picture**. On a 390 px phone, **Edit Alt Text…** and **Delete Picture** move into **More**. |
| **Edit chart** on a selected chart's frame | Open the Chart panel. The button shows on a coarse pointer only. |

### The action bar

On a touch screen the cell menu is one row of commands, centred above the selection, or below it when there is no room above: **Cut**, **Copy**, **Paste**, **Clear** (Clear Contents), **Fill** (**Down** and **Right**, as Ctrl+D and Ctrl+R fill), **Insert**, **Delete** and **New Note** or **Edit Note**. **More** lists the rest of the menu, such as **Paste Special…**, **Format Cells…**, **Show Field List** on a pivot and **Open Hyperlink** (a tap on a link that is not the active cell follows it, as Ctrl+click does with a mouse, Cmd+click on macOS). Commands that do not fit the screen's width move into More, from the end: on a 390 px phone, the note command; a tablet shows them all. Insert, Delete, Fill and More open their lists in the bar's place, under a Back row. Each command is a 44 px target, and menus on a touch screen show no keyboard shortcuts.

A long press opens the same bar where the browser makes one a menu, such as Chrome on Android. Rows you add to `contextMenu` open as a menu instead.

### Dialogs

On a touch screen a dialog's buttons paint a 36 px box inside their 44 px target, as Excel's phone dialogs and Fluent's touch controls do: a tap within 4 px of the box still presses it. Plain buttons are flat, a tint without an outline; the default button keeps its fill, and a colour button keeps the look of the lists beside it. On a phone (a window under 600 px), the actions over a dialog's list, such as the Rules Manager's **New Rule…** to **Move Down** and the Sort dialog's level buttons, fill a grid of equal cells, and a text field in a list's rows, such as a rule's **Applies to**, reads as text until you tap it. Lists and other pickers keep their outline.

## Mouse and pen

Mouse and pen work as on a desktop: a drag from a cell extends the selection, and hovering a resize boundary shows the resize cursor.

## Options

Touch has no options of its own. The gestures above follow the same settings as the mouse: for example, `readOnly: true` turns off drag-to-fill. Under a filter, hidden rows or a view sort, the fill handle still shows and fills only the rows that show, as in Excel.

## Edge cases and limits

- A `pointercancel` (for example, when the browser reclaims the gesture) abandons the drag without committing.
- The scroller sets `touch-action: pan-x pan-y`. This keeps native panning but disables double-tap zoom. A drag the grid captures cancels its `touchstart`, so the browser does not pan instead.
- A long press opens the cell or chart menu only where the browser fires `contextmenu` for one, such as Chrome on Android; iOS Safari does not. A tap on the active cell or the selected chart works in both.

## See also

- [Selection and keyboard](/docs/features/grid/selection-and-keyboard/#selection-model)
- [Resize, merge and fill](/docs/features/grid/resize-merge-and-fill/)
- [Accessibility](/docs/features/accessibility/)
