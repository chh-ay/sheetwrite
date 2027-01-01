---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Notes, links, merged cells and protected ranges always follow their cells, and undo puts them back exactly, also after someone else has inserted, deleted or moved rows and columns. Before, undoing a deleted note could put it on another row.

**What you have to change:**

- `ProtectedRange` and `CellHyperlink` have `ranges`, a list, in place of `range`. Write `ranges: [range]`. When a part of a link's cells moves away, or a row out of the middle of a protected range, it stays one link or range with several areas.
- `CellHyperlink` has no `style`. Format the cells of the link instead; without a format of their own they look like a link, as before.
- The target of a link keeps its address when rows, columns or cells are inserted, deleted or moved, as in Excel. It used to follow its cells. The link itself still moves with its own cell. A link whose target ends up past the sheet's last row or column stays, but can't be followed.
- A link to a sheet that is removed stays, with `target: { kind: "broken" }`. It used to disappear.
- Lists of links and protected ranges are in the order of their IDs.

A merge that loses all its cells but one goes away, as in Excel.

**Old workbooks still open when they have more than today's limits allow.** This is what happens to it:

- **Left out, because it shows nothing:** a merge of one cell, and an empty note.
- **Kept as it is:** a sheet name that Excel wouldn't take, a sheet id of any length, a note of more than 32,767 characters, and a label or `permissionKey` of more than 255 characters or with a line break. Only a new edit with such a text is refused.
- **Changed:** half of a character, such as a cut-off emoji, becomes `�`. A link or protected range with one `range` gets `ranges`, and a link loses its own `style`: it looks like a link again, unless its cells have a format.
- **In an XLSX file:** a note that is too long is cut, with a warning. A sheet name that Excel wouldn't take still stops the export, and the error names the sheet.
