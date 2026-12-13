---
"@sheetwrite/wasm": patch
---

A Bun app that uses Sheetwrite can ship as one executable built with `bun build --compile`. Under Bun, the engine's loader and `@sheetwrite/wasm/modules` import their `.wasm` files with `with { type: "file" }`, so the build embeds the primary module, every engine family and the version history's kernel. Before, the executable failed at start with `ENOENT` for a family or for the primary module unless the package was installed beside it. Node, Deno, browsers and bundlers read the files as before. See [Package a Bun app as one executable](https://www.sheetwrite.dev/docs/start/installation/#package-a-bun-app-as-one-executable).
