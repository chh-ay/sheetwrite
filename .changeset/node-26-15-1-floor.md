---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/formula-assist": patch
"@sheetwrite/queries": patch
"@sheetwrite/react": patch
"@sheetwrite/svelte": patch
"@sheetwrite/vue": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.
