---
"@sheetwrite/core": minor
"@sheetwrite/react": patch
"@sheetwrite/svelte": patch
"@sheetwrite/vue": patch
---

The date picker can show week numbers: `datePicker: { weekNumbers: "iso" }`, or `"locale"` for the way the column's locale counts. They are off by default.

The framework components compare the settings of `datePicker` and `rowSelection` by their fields. Settings written inline, such as `rowSelection={{ selectAll: "all" }}`, made a new grid on every render before.
