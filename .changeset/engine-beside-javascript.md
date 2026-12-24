---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

**Upgrading? Add one line to pages that start with a sheet.** The engine is larger than in 0.8.1. Without the line, the first visit shows its values about 0.2 seconds later than with 0.8.1; with it, about 0.1 seconds sooner (measured on "Fast 4G" with a slow processor). The line lets the engine download beside your JavaScript instead of after it. With Vite, also for React, Vue and Svelte, it is the new plugin:

```ts
import { sheetwrite } from "@sheetwrite/core/vite";

export default defineConfig({ plugins: [sheetwrite()] });
```

In Next.js, put the script into the page:

```tsx
import { engineDownloadScript } from "@sheetwrite/core/engine-download";

const engine = new URL("@sheetwrite/wasm/engine.wasm", import.meta.url);

<script dangerouslySetInnerHTML={{ __html: engineDownloadScript(engine) }} />;
```

**The engine now starts from two files.** The first holds the code that everyday work runs, and `families/rest.wasm` the other part. Bundlers that copy the engine by themselves copy both. If you copy `sheetwrite_wasm_bg.wasm` by hand, as with Bun or esbuild, copy the folder `families` too: the engine doesn't start without `families/rest.wasm`.

**Breaking:** `initSync` and the type `SyncInitInput` are gone from `@sheetwrite/wasm`, because one call can't bring both files. Use `await load()` or `await createEngine()`. `createEngineFromModule` also takes the whole compiled engine now (`engineModules`), and then needs no `load()` before. With only `getModule()` of a running engine, a browser needs an engine that was loaded before.

For webpack, Bun, esbuild and other setups, the docs have the line to copy. All of them work with a strict Content Security Policy. In development, a page that could use this says so once in the console. See [Make the first load faster](https://www.sheetwrite.dev/docs/start/first-load/).
