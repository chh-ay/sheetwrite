---
"@sheetwrite/core": patch
---

The doc comments of `ChangeEvent.changes` and `Store.setDetailedChangeCapture` name the operations that add their cells to `changes` only while detailed change capture is on: `setBlock`, `restoreBlock`, `clearRange`, `moveCells`, `moveRows`, `moveColumns` and `permuteRows`. They also say when capture is on by default: when the grid has a row bridge.
