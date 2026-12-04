---
"@sheetwrite/core": minor
---

Core's published JavaScript loads in a few files instead of one per source module: one Rolldown build over every entry point, with shared chunks and every lazily loaded feature still in a file of its own. A fresh `import "@sheetwrite/core"` in Node or Bun opens far fewer files. The code stays readable: not minified, with every name kept. App bundlers still drop what a page does not use.

**Breaking:** `createRibbon` and `RibbonOptions` move from `@sheetwrite/core/shell` to `@sheetwrite/core/shell/ribbon`, and `createToolbar` and `ToolbarOptions` to `@sheetwrite/core/shell/toolbar`, because the shell loads them on demand. Their behavior is unchanged. Imports of internal files under `@sheetwrite/core/dist/` no longer resolve; use the entry points. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
