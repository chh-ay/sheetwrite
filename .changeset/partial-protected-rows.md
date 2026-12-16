---
"@sheetwrite/core": patch
---

A protection resolver can answer `"retry-rows"` to lock some rows of a paste, a range write or Clear Contents instead of the whole write. The store asks again for each row that the write changes inside that range. It writes the rows that every range allows, and reports one protection issue for each run of rows that one range denies, with the denied cells as its `range`. Undo and redo cover only the rows that were written. Under `mutationPolicy: "atomic"`, a denied row still refuses the whole transaction. Resolvers that answer only `"allow"` or `"deny"` work as before. Also fixed: a transaction changed by the protection policy is admitted against the resource limits again, even without a resolver.
