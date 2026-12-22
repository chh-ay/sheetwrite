---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Pivot tables order "(blank)" and pick Top 10 items as Excel does, and an edited pivot shows the same as a new one. "(blank)" is first when a field is sorted Z to A, and follows its value in a sort by value; Running Total and Difference From count in the order shown. Top 10 by items keeps every item tied with the last one. The caption of a report filter changes with the filter. Editing a source row in the same change as a filter could stop the engine, and the source of a pivot with a Top 10 filter used more memory with every edit.
