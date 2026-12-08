---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/react": minor
"@sheetwrite/vue": minor
"@sheetwrite/svelte": minor
---

Sorting and AutoFill take Excel's custom lists. The Sort dialog's Order list ends in Custom List…, which opens Excel's Custom Lists dialog with the built-in day and month lists and the user's own: text in the chosen list sorts in its order before every other value, or after them in reverse. A sort key's new `customList` does the same in code and exports to XLSX. `config.customLists` holds the user's lists, which AutoFill continues too, and the `custom-lists-change` event (`onCustomListsChange` in the adapters) reports the lists the user adds, edits or deletes. AutoFill also takes the letter case of a list entry from its first two letters, as Excel does: `mOn` fills `tue`, `MOn` fills `TUE`.
