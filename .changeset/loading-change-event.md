---
"@sheetwrite/core": patch
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/svelte": patch
---

Report loading changes and show placeholders in dense mode. The new `loading-change` grid event, `{ sheet, waiting }`, fires when the rows the grid shows start or stop waiting on `getRows`; React forwards it as `onLoadingChange`, Vue as `@loading-change` and Svelte as `onLoadingChange`. In dense datasource storage, an empty cell whose rows have not arrived now paints the same static loading bar as paged storage and reads as "Loading" to screen readers; `getCell`, copy and export still return it as empty.
