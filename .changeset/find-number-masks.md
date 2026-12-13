---
"@sheetwrite/wasm": patch
---

Find's first digit is faster on large sheets. With the number texts written ahead (`findTextsStart` / `findTextsBuild`), each number also keeps which digits, `-` and `.` its text holds. A one-character query reads those marks alone, and a longer one compares only the texts that hold all of its characters.
