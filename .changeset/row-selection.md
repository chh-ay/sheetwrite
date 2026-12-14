---
"@sheetwrite/core": minor
"@sheetwrite/react": minor
"@sheetwrite/vue": minor
"@sheetwrite/svelte": minor
---

An optional checkbox column for picking rows. `rowSelection: true` puts a checkbox before each row number and a select-all box in the corner, whose menu offers Select visible rows, Select all rows and Clear selection. Checks stay on their sheet rows through sorts, filters, hidden rows and row inserts or deletes; read and set them with `getSelectedRows`, `setSelectedRows`, `selectAllRows` and `clearRowSelection`, and follow them with the `row-selection-change` event (`onRowSelectionChange` in the adapters). The checkboxes work from the keyboard and with a screen reader, and the whole row header is the target on a touch screen.
