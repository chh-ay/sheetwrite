---
"@sheetwrite/core": minor
---

Node and Bun load a bundled build of core: the `node` and `bun` export conditions of every entry point resolve to `dist/bundled/`, one build in which all entry points share each module. A fresh `import "@sheetwrite/core"` opens 35 files instead of 157, so it starts about 40% faster in Node and 20% faster in Bun. Bundlers keep the per-module files and drop what a page does not use, as before. The code stays readable: not minified, every name kept. Imports of internal files under `@sheetwrite/core/dist/` are not supported; use the entry points.
