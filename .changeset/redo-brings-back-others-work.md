---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Undo and redo leave cells alone that someone else has written in since.

- **A cell that you both wrote:** you typed 1, someone else typed 7 over it, and your undo or redo replaced the 7. Now the 7 stays, and the rest of your step is undone. The status bar says how many cells were left out, and the `history-step` event has the number as `spared`.
- **Redo of inserted rows:** you inserted rows, someone else typed in them, and you pressed undo and then redo. The rows came back empty. An undo that would delete or cover what someone else wrote is now refused, and the message names the cell.
- **An undo that stays refused:** the first refusal keeps the step, so it works again once the reason is gone. If the next undo is refused for the same reason, that step and the ones before it are given up, with a message. Before, such a step blocked every older one.
