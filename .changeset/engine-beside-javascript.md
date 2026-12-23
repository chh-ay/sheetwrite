---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

**Pages that start with a sheet can show it sooner.** The engine can now download beside your JavaScript instead of after it. With Vite, add the new plugin:

```ts
import { sheetwrite } from "@sheetwrite/core/vite";

export default defineConfig({ plugins: [sheetwrite()] });
```

For Next.js, webpack and other setups, `engineDownloadScript(address)` from `@sheetwrite/core/engine-download` gives you the short script for the page. Both work with a strict Content Security Policy. In development, a page that could use this says so once in the console. See [Make the first load faster](https://www.sheetwrite.dev/docs/start/first-load/).
