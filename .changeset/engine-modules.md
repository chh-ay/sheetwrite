---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

**Breaking:** the engine can start from the whole set of compiled modules, and its WASM files have stable subpaths. `initSheetwrite({ source })` and the adapters' `wasmSource` take `EngineModules`, `{ engine, families }`, with a `WebAssembly.Module` for the primary and every family. With it, the engine reads and fetches no `.wasm` file. This lets it run on Cloudflare Workers, where WebAssembly cannot be compiled from bytes and a family loaded from its URL failed with `Fetch API cannot load`, and one compiled set can serve every worker. `@sheetwrite/wasm/modules` exports one as `engineModules`: Node and Deno compile it with `import source`, Workers through wrangler's `.wasm` module imports, and Bun, which cannot parse `import source` yet, by compiling the same files. It also exports `historyModule` for the version history's `kernel` option.

```ts
import { initSheetwrite } from "@sheetwrite/core";
import { engineModules } from "@sheetwrite/wasm/modules";

await initSheetwrite({ source: engineModules });
```

A compiled engine that lacks a family, or holds something other than a `WebAssembly.Module`, makes `initSheetwrite()` reject with `initialization-failed`, naming each family at fault. In Node, the start takes as long as before.

Migration: `@sheetwrite/wasm/wasm` is now `@sheetwrite/wasm/engine.wasm`, and `@sheetwrite/wasm/history/wasm` is `@sheetwrite/wasm/history.wasm`; each family is at `@sheetwrite/wasm/families/<family>.wasm`. `source` and `wasmSource` no longer take a compiled `WebAssembly.Module` alone, which held only the primary while the families were still fetched and compiled from bytes: pass `{ engine, families }` or `engineModules` instead. A URL, `Request`, string or bytes of the primary works as before. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
