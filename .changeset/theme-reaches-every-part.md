---
"@sheetwrite/core": minor
---

The `theme` option colours everything in the grid, not only the canvas. The cell editor, the date picker, the list and checkbox of data validation, the freeze bars and charts showed the default colours of the stylesheet, brown freeze bars for example, unless the app also set the `--sheetwrite-*` properties.

The new `freezeBars: false` in `config` hides the two bars that a user drags to freeze rows and columns, for a small grid in a page.
