---
"@sheetwrite/core": patch
---

Transactions are all-or-nothing. When the engine refuses an operation (moving part of a table or PivotTable, or splitting a merged cell), the whole transaction returns `rejected` with the operation's index, and the operations before it are rolled back. This applies to local transactions, remote operations and undo and redo. Before, those operations were dropped and the rest applied. A lone refused operation now returns `rejected` instead of `noop`.
