---
"@sheetwrite/wasm": patch
---

The engine's writer for `.xlsx` files writes the filter, the sort and the style of a table. Before, it refused a table that had one of them. It still refuses a table when one of its filter's conditions couldn't be read, such as a filter by icon.

The engine's reader for `.xlsx` files takes the color of a filter or a sort from where Excel writes it. Before, a filter by yellow became one by white. Files opened in the grid aren't affected, because the grid has a reader of its own.
