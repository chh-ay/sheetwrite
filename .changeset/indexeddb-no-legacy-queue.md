---
"@sheetwrite/core": minor
---

`IndexedDbPendingCommitStorage` no longer migrates pending commits stored by 0.1.0. A database still in the 0.1.0 layout opens with an empty queue; its old records are dropped rather than replayed. Commits stored by any later version load as before. Nothing to change in your code.
