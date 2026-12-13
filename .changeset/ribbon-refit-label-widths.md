---
"@sheetwrite/core": patch
---

The ribbon and the toolbar fit again when their buttons change width while their own width stays the same: a stylesheet a dev server injects after the first layout, a web font that arrives late, or a theme with another font. Before, a cold first load could leave groups such as Styles and Cells as stacked small buttons at a width that shows them large. A load whose widths do not change keeps its first fit, so nothing moves. A change while a menu such as More is open waits until it closes, then fits.
