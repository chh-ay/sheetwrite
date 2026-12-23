---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

When a paged sheet holds as many unsaved cells as `dirtyCellLimit` allows:

- Undo and redo still work. They were refused until enough changes were saved.
- The grid tells the user in a notice why another edit changed nothing and what to do: "A sheet can hold 1,000,000 changed cells that aren't saved yet, and this would be more. Save your changes, then try again." Before, only the `mutation-rejected` event said something, in words for developers.
