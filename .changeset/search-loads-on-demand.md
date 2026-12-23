---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

The engine's search loads when Find opens or the first search runs, as the engine family `search`, so that pages that never search don't download it. Searching doesn't wait for it. Until it arrives, Sheetwrite finds the same cells in JavaScript, which takes longer on a large sheet. `loadEngineFamilies(["search"])` loads it earlier.

If you call `CellStore.search` or its `findTexts…` methods from `@sheetwrite/wasm` directly in a browser, call `await families.load(["search"])` first.

Find in JavaScript, which a custom store also uses, now finds `TRUE` and `FALSE` with Match case, numbers from 1e21 up and below 1e-6 by their digits, and `i` with a wildcard search for `ı`, as the engine does. Replace follows the same rule for `ı`.
