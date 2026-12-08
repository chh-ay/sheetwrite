---
"@sheetwrite/wasm": patch
---

Internal: PMT, IPMT, PPMT and RATE take their loan terms as one value, XNPV and XIRR their dated cash flows, and the dependency depth walk its inputs, so four more engine functions take at most five arguments. No behaviour changes.
