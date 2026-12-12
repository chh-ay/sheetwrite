---
"@sheetwrite/core": minor
---

A grid in a shadow root takes its styles from one import: `import sheet from "@sheetwrite/core/styles.css" with { type: "css" }` gives a `CSSStyleSheet`, and `shadowRoot.adoptedStyleSheets = [sheet]` styles the grid and the menus, lists and dialogs it opens in that root. The icon sheet still loads from `styles/icons.svg`. Before, a shadow root could not use the stylesheet: `styles.css` was a list of `@import`s, and a module or constructed stylesheet drops `@import` rules.

`styles.css` is now one generated file with every part inlined, in the same order. `import "@sheetwrite/core/styles.css"` and a `<link>` to it load the same rules as before, a `<link>` in one request instead of twelve, and the parts under `@sheetwrite/core/styles/` are unchanged. TypeScript needs an ambient declaration for CSS module scripts, which Sheetwrite does not ship; see [Shadow DOM](https://www.sheetwrite.dev/docs/features/formatting/styles/#shadow-dom).
