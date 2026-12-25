---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

21 functions that few workbooks use now load the first time a formula calls one, so that pages without them don't download them. They join the engine families that hold the functions of their area:

- `finance`: `PV`, `FV`, `PMT`, `IPMT`, `PPMT`, `NPV`, `IRR` and `RATE`
- `text`: `PROPER`, `REPT`, `CLEAN`, `CHAR`, `CODE`, `UNICHAR`, `UNICODE` and `NUMBERVALUE`
- `dates`: `WEEKNUM`, `WORKDAY`, `NETWORKDAYS`, `YEARFRAC` and `DAYS360`

Until its family arrives, such a formula shows `#GETTING_DATA`, as other functions on demand do. To have them from the start, name the families: `await createGrid(host, { workbook, engine: { preload: ["finance", "text", "dates"] } })`.

Conditional formatting rules, data validation rules and the preview of a formula now ask for the code their functions need. Before, a validation rule let the first entry pass while its function was loading, a color rule waited for the next edit, and a preview kept showing that it was loading.
