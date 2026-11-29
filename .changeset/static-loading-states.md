---
"@sheetwrite/core": patch
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/svelte": patch
---

Show loading states without animating the canvas. A cell whose page has not loaded in paged datasource storage, and a formula that reads one, now paints a static bar in the new `--sheetwrite-skeleton` colour (the text colour at 12 % over the cell) instead of the `#LOADING!` text; `getCell`, copy and export still return `#LOADING!`. The grid's `role="grid"` element carries `aria-busy="true"` while the rows it shows wait on `getRows`, and reads a loading cell as "Loading". The React, Vue and Svelte hosts carry `aria-busy="true"` while the WASM runtime initializes.
