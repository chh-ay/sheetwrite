---
"@sheetwrite/core": patch
---

On an iPhone or iPad, a tap on an item of a dropdown list chooses it. Before, in Safari the tap did nothing in the dialogs' dropdowns (Sort, Format Cells, Format Axis and the others), in a data validation list and on the Auto Fill Options button: the list kept its field's focus by cancelling the press's `pointerdown`, and WebKit sends no click after a touch whose `pointerdown` was cancelled. The lists now cancel `mousedown`, as the menus do, so a mouse press still leaves the focus where it was.
