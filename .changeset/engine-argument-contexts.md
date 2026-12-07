---
"@sheetwrite/wasm": patch
---

The engine's storage, query, pivot, window and formula-writing code now passes related values together: a paged sheet's shape, a text search's options, a cell reference's parts, a moved column's cells and the place a range write lands. Block writes check their input in named steps before they change any cell. Behaviour is unchanged.
