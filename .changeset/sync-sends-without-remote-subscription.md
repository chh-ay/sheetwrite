---
"@sheetwrite/core": minor
---

`SyncCoordinator` sends local edits whether or not the app listens to remote edits. Calling the function that `subscribe` returns, or a remote source that failed, used to stop sending without an error until `setOnline(true)`.

- A remote stream that ends by itself sets `state.connection` to `"error"` and fires an `error` event, as a stream that fails does. Before, it stayed `"online"`.
- `state.connectionError` says why remote edits stopped arriving. Call `subscribe` again to receive them: `setOnline(true)` no longer hides a broken source. The error ends by itself when remote edits arrive again, for example after a second try at filling a version gap.
- The version history panel says when changes from other people are not arriving, and saves a version while only the remote source is broken.

**Breaking:** `flush()` resolves to an object that says whether every local edit is saved, instead of an array.

```ts
// Before
const responses = await sync.flush();
if (sync.pendingCount === 0) showSaved();

// After
const result = await sync.flush();
if (result.status === "saved") showSaved();
else showWaiting(result.reason); // "offline", "conflict", "sending" or "destroyed"
// result.responses holds the server's responses
```
