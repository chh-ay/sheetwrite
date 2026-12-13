---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

**Breaking:** Sheetwrite now states the oldest browsers and Node it runs on, and needs Chrome 140, Edge 140, Firefox 133, Safari 18.2 (on macOS and iOS) or Node 25, or later versions. Node 24 is no longer supported. On an older runtime `initSheetwrite()` rejects with a `SheetwriteError` whose `code` is the new `"unsupported-runtime"`, and whose message names these versions.

These are the first versions with the `Uint8Array` base64 and hex methods, which now write, read and check all base64 and hex text. Workbooks that keep large parts of their source file, such as pictures or an Excel data model, open and save several times faster: with an 8 MB picture, opening takes about a sixth of the time and saving about a third. Committing a sort of a million rows is about 30 ms faster.

Migration: move servers and scripts that load `@sheetwrite/*` packages to Node 26, the long-term support release. A host that still serves older browsers can catch `"unsupported-runtime"` and show its own message, or stay on 0.7. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/) and [Supported browsers](https://www.sheetwrite.dev/docs/start/installation/#supported-browsers).
