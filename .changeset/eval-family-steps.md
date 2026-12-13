---
"@sheetwrite/wasm": patch
---

Internal: the criteria and reference function families call one method per function, the database functions gather matching records in a named tally, and the engineering math dispatcher calls one function per rule. No behaviour changes.

The regression fit behind LINEST, LOGEST, TREND and GROWTH runs as named phases: centering the data, a QR factor that drops dependent columns, back substitution, and the statistics.

LET expansion keeps its state in one `LetExpansion`, with each binding a named `LetBinding`, instead of threading a tuple list and two counters through every call.
