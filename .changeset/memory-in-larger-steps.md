---
"@sheetwrite/wasm": patch
---

A wide sheet with few cells opens at once and takes little memory. An `.xlsx` file with a full first row and one cell in row 1,200 took 13 seconds and 1 GB; it now takes under a second and about 200 MB.
