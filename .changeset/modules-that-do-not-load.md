---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Functions that load on demand cope better with a bad connection.

- Each engine family installs as soon as it arrives. One that fails or is slow no longer keeps the others' formulas at `#GETTING_DATA`.
- A family that fails is tried again after 1, 2, 4 and 8 seconds, then when the browser is back online and at the next edit. Before, each painted frame could ask for it again.
- The new grid event `engine-family-error` tells your app once per outage, with the families and the cause. The waiting cells then show the text `#GETTING_DATA` instead of the loading bar.
- In `@sheetwrite/wasm`, `families.loadPending` takes `{ names, retry }`, and `families.onFailure` and `families.hasFailed` are new.
