---
"@sheetwrite/xlsx": patch
---

Exported text keeps its carriage returns (`\r`): they are written as `_x000D_`, as Excel writes them. Before, they were written as is, and Excel, which reads a raw `\r\n` as `\n` and a lone `\r` as `\n`, lost them.
