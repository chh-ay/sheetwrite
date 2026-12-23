---
"@sheetwrite/core": minor
---

The `theme` option colours everything in the grid, not only the canvas. The cell editor, the date picker, the list and checkbox of data validation, the freeze bars and charts showed the default colours of the stylesheet, brown freeze bars for example, unless the app also set the `--sheetwrite-*` properties.

Two things change for an app that sets these properties itself:

- **Changing them later**, for example when the page turns dark: call `grid.replaceTheme(undefined)` after the change, or `grid.replaceTheme(theme)` with your `theme` option. The cells have always needed this call. The parts over the cells followed without it, so a grid could be half dark; now everything changes together.
- **Setting them on `.sheetwrite-viewport`** no longer has an effect. Set them on the element you pass to `createGrid`, or on one around it, or pass the colours as `theme`.

The new `freezeBars: false` in `config` hides the two bars that a user drags to freeze rows and columns, for a small grid in a page.
