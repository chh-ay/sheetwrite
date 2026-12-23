---
title: Notices and progress
description: Tell users what happened with notices that never block the grid, and show long work in the status bar, with screen reader announcements.
order: 120
icon: status-bar
---

`grid.notify` shows a notice over the grid's cells: what happened, with an optional button such as Undo. `grid.progress` shows that work is running, where Excel shows Calculating.

```ts prelude="core" partial="requires a grid" title="Say what happened, with Undo"
grid.notify({
  message: "Pasted 120 cells.",
  kind: "success",
  action: { label: "Undo", run: () => grid.undo() },
});
```

## Notices

| Field | Meaning |
| --- | --- |
| `message` | What happened, in one sentence. |
| `kind` | `"info"` (the default), `"success"`, `"warning"` or `"error"`: the notice's icon and colour. |
| `action` | One button, `{ label, run }`. Pressing it dismisses the notice, runs `run`, and gives the keyboard back to the grid, so Ctrl+Z undoes what the button did. |
| `duration` | Milliseconds the notice stays. 5 s for info and success, 8 s for a warning or a notice with an action, and 10 s for an error by default; `0` keeps it until it is dismissed. |

`notify` returns `{ dismiss() }`.

- A notice never takes the focus. The time left runs only while the pointer is not over the notices and the focus is not in them; a thin bar along its bottom shows it.
- Notices stack at the bottom end of the cells, newest nearest the edge, and at most three show, as many as fit above the sheet tabs: older ones wait and show again as shown ones go. When the active cell is behind them, they move to the top of the cells, under the column headers, so they never cover the active cell. In a grid narrower than 600 px they take its width. They never cover the formula bar, which lies outside the grid's cells.
- Screen readers read each notice once when it shows: a warning or an error at once, an info or success notice when the reader is free. The notices are a region named Notifications.
- In the full spreadsheet layout (`createSpreadsheetShell`), F6 and Shift+F6 reach the notices between the sheet and the sheet tabs, as Office's F6 reaches its message bar. Escape dismisses the focused notice and returns to the sheet.

The grid's own outcomes use notices: a paste the grid refused, cells a validation rule refused, rows a cut or paste moved while a filter hid them, a failed export with Try again, a failed command, and a Refresh All that finished.

## Progress

```ts prelude="core" partial="requires a grid and an upload function" title="Show an upload's progress"
declare function upload(onProgress: (share: number) => void): Promise<void>;

const progress = grid.progress({ message: "Uploading Sales.xlsx" });
await upload((share) => progress.update({ value: share }));
progress.done({ message: "Uploaded Sales.xlsx.", kind: "success" });
```

| Field | Meaning |
| --- | --- |
| `message` | What runs, such as `Importing Sales.xlsx`. |
| `value` | Share done, from 0 to 1. Without it the bar shows that work runs without a known share. |
| `count` | Items still to go, shown as `12 left`. |
| `cancel` | Stops the work; the prominent presentation shows Cancel for it. |

`progress` returns `{ update(changes), done(outcome?) }`. `done` removes the progress; an `outcome` notice, when given, shows after it.

- Progress shows only after 400 ms, so fast work never flashes, and once shown it stays at least 600 ms.
- In the full spreadsheet layout it shows in the status bar, before the cell mode, as Excel shows `Calculating: 45%`: the message, the share or the count, and a bar. When several tasks run, the earliest shows, with `+1` for each other one.
- A screen reader hears the message once when the progress shows and once when it ends. The bar is a `progressbar` with `aria-valuenow`; a new share does not announce itself.
- The grid's own long work uses it: an XLSX import and export, Refresh All, and the calls of [async functions](/docs/features/formulas/custom-functions/#async-functions).

## Presentation

| `progress` in `createGrid` options | Effect |
| --- | --- |
| `"statusBar"` (default) | Progress shows in the status bar of the full spreadsheet layout. |
| `"prominent"` | Progress shows in a bar under the column headers. A grid on its own always uses it, since it has no status bar. |

## Theming

Notices take the shared tokens: `--sheetwrite-color-surface`, `--sheetwrite-color-border-subtle` and `--sheetwrite-elevation-2` for the card, and `--sheetwrite-color-accent`, `--sheetwrite-success`, `--sheetwrite-warning` and `--sheetwrite-danger` for each kind's tone. See [Styles and themes](/docs/features/formatting/styles/).

## See also

- [Status bar](/docs/features/grid/status-bar/)
- [Grid methods](/docs/features/grid/grid-methods/)
- [Keyboard shortcuts](/docs/features/grid/keyboard-shortcuts/)
