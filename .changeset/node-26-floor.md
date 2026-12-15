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

Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Every package declares `engines: { "node": ">=26" }`, so npm warns when it is installed on an older Node, and the `unsupported-runtime` message names Node 26.
