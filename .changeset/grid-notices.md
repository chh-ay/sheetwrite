---
"@sheetwrite/core": minor
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/svelte": patch
---

`grid.notify({ message, kind, action, duration })` shows a notice over the grid's cells: info, success, warning or error, with an optional button such as Undo. Notices never take the focus, stay clear of the active cell, clear themselves after their duration (which stops while the pointer is over them or the focus is in them), stack up to three, and are read once by screen readers, a warning or an error at once. In the spreadsheet shell, F6 reaches them and Escape dismisses one.

`grid.progress({ message, value, count, cancel })` shows long work after a short delay, in the shell's status bar as Excel shows Calculating, and returns `update()` and `done(outcome?)`. Screen readers hear it once when it shows and once when it ends. The grid option `progress: "statusBar" | "prominent"` chooses where it shows.

The grid's own messages are notices: a refused paste, cells a validation rule refused, rows a filter hid during a cut or paste, a failed command, and a failed export, which now offers Try again. XLSX import and export and Refresh All show their progress, and so do async custom functions: `Waiting on 3 results`, with Cancel aborting the calls.
