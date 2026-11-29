---
"@sheetwrite/core": patch
---

Sorting a range whose merged cells are not all the same size now says "To do this, all the merged cells need to be the same size." in an alert, as Excel does, instead of doing nothing. Deleting a sheet that holds data asks "Sheetwrite will permanently delete this sheet. Do you want to continue?" (Delete or Cancel) first; an empty sheet is still deleted at once. Move or Copy opens in the shared modal dialog, with a "Before sheet:" list in the dialog's font and "Create a copy". The Keyboard shortcuts panel shows one line ("No command matches …") instead of an empty table when nothing matches, and the AutoFilter value list is only as tall as its rows, up to nine, and scrolls beyond them. Dialogs are centred in the window again on a page with a classic scroll bar or a reserved scroll bar gutter; they sat half its width to one side. The Sort panel's buttons are Excel's "Add Level" and "Delete Level".
