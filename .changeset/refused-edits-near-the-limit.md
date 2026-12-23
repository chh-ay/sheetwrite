---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

On a sheet with a data source, an edit that is refused near the limit of unsaved cells leaves the sheet as it was. Before, rows that the edit had removed could stay blank, with the error "Transaction rollback failed". Moved rows and columns now count towards the limit, and a cut that inserts cells is no longer refused although it fits. If an edit can be neither finished nor taken back, its grid now reports `engine-failed` and stops, instead of going on with half an edit; other grids go on.
