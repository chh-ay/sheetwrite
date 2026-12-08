---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/formula-assist": patch
"@sheetwrite/queries": patch
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.
