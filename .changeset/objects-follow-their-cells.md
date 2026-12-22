---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Notes, links, merged cells and protected ranges always follow their cells, and undo puts them back exactly, also after someone else has inserted, deleted or moved rows and columns. Before, undoing a deleted note could put it on another row.

**What you have to change:**

- `ProtectedRange` and `CellHyperlink` have `ranges`, a list, in place of `range`. Write `ranges: [range]`. When a part of the cells moves away, one protected range or link keeps several areas.
- `CellHyperlink` has no `style`. Format the cells of the link instead; without a format of their own they look like a link, as before.
- A link to cells that are deleted stays, with `target: { kind: "broken" }`. It used to disappear.
- Lists of links and protected ranges are in the order of their IDs.
- Workbooks and version history saved with `range` are refused.
- A sheet needs a name that Excel takes, also in a workbook that your app builds itself: "Plan/Actual" is refused now. The same goes for ids, labels and permissions of more than 255 characters or with a line break, and for notes of more than 32,767 characters. The error of a snapshot names the field.

A merge that loses all its cells but one goes away, as in Excel.
