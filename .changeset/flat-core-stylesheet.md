---
"@sheetwrite/core": minor
---

A grid in a shadow root takes its styles from one import: `import sheet from "@sheetwrite/core/styles.css" with { type: "css" }` gives a `CSSStyleSheet`, and `shadowRoot.adoptedStyleSheets = [sheet]` styles the grid and the menus, lists and dialogs it opens in that root. The icon sheet still loads from `styles/icons.svg`. Before, a shadow root could not use the stylesheet: `styles.css` was a list of `@import`s, and a module or constructed stylesheet drops `@import` rules.

`@sheetwrite/core/styles.css` now resolves to `dist/styles.css`, which the core build writes with every part inlined, in the same order. `import "@sheetwrite/core/styles.css"` loads the same rules as before, and a `<link>` to the URL it resolves to loads them in one request instead of twelve. The package-root `styles.css`, which a page may link by its file path, is still the list of parts, and the parts under `@sheetwrite/core/styles/` are unchanged. TypeScript needs an ambient declaration for CSS module scripts, which Sheetwrite does not ship; see [Shadow DOM](https://www.sheetwrite.dev/docs/features/formatting/styles/#shadow-dom).
