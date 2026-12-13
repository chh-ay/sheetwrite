---
"@sheetwrite/wasm": patch
---

The engine's storage, query, pivot, window and formula-writing code now passes related values together: a paged sheet's shape, a text search's options, a cell reference's parts, a moved column's cells and the place a range write lands. Long functions are split into their steps: block writes check their input before they change any cell, the formula writer has one writer per kind of node, and the memory transfer reads and writes one section at a time. Behaviour is unchanged.
