---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Your own functions work on a site whose Content Security Policy allows `connect-src 'self'` only. The engine code that registers them was a small module of its own. Vite could put it into the JavaScript as a `data:` URL, which such a policy blocks, and `initSheetwrite` failed. It is now part of the main module.

**Breaking:** the engine family `functions` is gone. If your add-on lists it, remove it: `engineFamilies: ["functions"]` becomes no `engineFamilies` at all. Apps that use `functionsAddon` change nothing. An unknown family name now gives an error that names it.
