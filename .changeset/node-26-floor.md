---
"@sheetwrite/charts": minor
"@sheetwrite/core": minor
"@sheetwrite/formula-assist": minor
"@sheetwrite/queries": minor
"@sheetwrite/react": minor
"@sheetwrite/svelte": minor
"@sheetwrite/vue": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.
