---
"@sheetwrite/wasm": patch
---

A local edit on a paged sheet that is far from every other edit uses less memory. A 4,096-row dirty block that holds one edit no longer keeps row lists; it gets them when a second edit lands in it. 100 edits 10,000 rows apart on a 1,000,000-row sheet now hold 4,424 bytes of edits, down from 8,224 in 0.7 and 5,679 in 0.6.1. Edits close together keep their layout and memory.
