---
"@sheetwrite/wasm": patch
---

VDB, AMORDEGRC, AMORLINC and HYPGEOM.DIST count their periods and successes with an integer, so a count past 2^53 can no longer keep a recalculation running forever. The engine's Clippy lints that reached zero are now denied.
