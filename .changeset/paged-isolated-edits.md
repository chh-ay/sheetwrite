---
"@sheetwrite/wasm": patch
---

A local edit on a paged sheet that is far from every other edit uses less memory. Its 4,096-row dirty block no longer keeps row lists for a single edit; the block gets them when a second edit lands in it. 100 edits 10,000 rows apart on a 1,000,000-row sheet now hold about half the dirty bytes they did in 0.7, and less than in 0.6.1. Edits close together keep the same layout and memory as before.
