---
"@sheetwrite/core": minor
---

**Breaking:** sync, collaboration and rebase move to their own entry point, `@sheetwrite/core/sync`. `SyncCoordinator`, `CommentCoordinator`, `PresenceCoordinator`, `rebaseDocumentOperations`, `SyncProtocolError`, `SyncPendingCapacityError`, `DEFAULT_SYNC_COORDINATOR_LIMITS` and their types are no longer exported from `@sheetwrite/core`, so a grid that does not sync never loads this code.

Migration: import these names from `@sheetwrite/core/sync` instead, for example `import { SyncCoordinator } from "@sheetwrite/core/sync";`. Their behavior is unchanged. The persistence contract (`PersistenceAdapter`, `MemoryPersistenceAdapter`, `PendingCommit`, `VersionedOperation`, `RemoteOperationSource`) stays in `@sheetwrite/core`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
