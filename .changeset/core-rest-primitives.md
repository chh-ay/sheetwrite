---
"@sheetwrite/core": patch
---

The find and replace bar is laid out again on the shared control primitives. The search field shows its match count inside, and Previous, Next, Find all, Replace, Options and Close are icon buttons with tooltips. Replace and Options are toggles. The replace field lines up with the search field and stays hidden until Ctrl/Cmd+H or the Replace toggle shows it. Options are aligned label and select pairs. Find all results are a table with a sticky header, and they drop the Formula column when no match has a formula. The icon sheet gains the `findPrevious`, `findNext`, `findAll`, `replace` and `close` glyphs, which `config.icons` can override.

The dashboard, chart frames, cell notes, input messages and the status notice also use the primitives and CSS tokens, so they follow `--sheetwrite-py`, `--sheetwrite-px`, the font size and the radius policy along with every other control. A selected chart now marks itself with `data-selected` instead of the `sheetwrite-object-selected` class, and a slicer value no row has is marked `data-empty` instead of `data-no-data`.
