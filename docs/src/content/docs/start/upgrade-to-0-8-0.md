---
title: Upgrade to 0.8.0
description: Move the sync, collaboration and rebase imports to @sheetwrite/core/sync.
---

Each section lists what changed in 0.8.0 and what replaces it. "Before" code
is 0.7 code, and "after" code is 0.8.0 code.

## Update packages together

Install 0.8.0 for every `@sheetwrite/*` package that you use. Packages from
different versions are not supported together.

| 0.7 | 0.8.0 |
| --- | --- |
| `import { SyncCoordinator } from "@sheetwrite/core"` | `import { SyncCoordinator } from "@sheetwrite/core/sync"` |

## Sync and collaboration move to `@sheetwrite/core/sync`

`SyncCoordinator`, `CommentCoordinator`, `PresenceCoordinator`,
`rebaseDocumentOperations` and the types and errors that go with them are no
longer exported from `@sheetwrite/core`. Import them from
`@sheetwrite/core/sync`. Nothing else about them changes. A grid that does not
sync never loads this code, even from a bundled build.

Split each import: keep the grid and persistence names on `@sheetwrite/core`
and take the sync names from `@sheetwrite/core/sync`.

```ts compile title="Import sync from its entry point"
import type { Grid, PersistenceAdapter } from "@sheetwrite/core";
import { rebaseDocumentOperations, SyncCoordinator } from "@sheetwrite/core/sync";

export function connect(grid: Grid, adapter: PersistenceAdapter, documentId: string, serverVersion: number) {
  return new SyncCoordinator(grid, adapter, { documentId, serverVersion });
}
export { rebaseDocumentOperations };
```

These names move:

| Group | Names |
| --- | --- |
| Sync | `SyncCoordinator`, `SyncPendingCapacityError`, `SyncProtocolError`, `DEFAULT_SYNC_COORDINATOR_LIMITS`, and the types `SyncCoordinatorOptions`, `SyncCoordinatorEvent`, `SyncCoordinatorLimits`, `SyncPendingQueueLimits`, `SyncPendingCapacityState`, `SyncStateSnapshot`, `SyncActivityState`, `SyncConnectionState`, `SyncConflictRecovery`, `SyncConflictReloadReason`, `SyncVersionGapRequest`, `SyncProtocolErrorCode`, `PendingCommitStorage`, `PendingCommitLoadOptions` |
| Comments and presence | `CommentCoordinator`, `PresenceCoordinator`, and the types `CommentAdapter`, `CommentAnchor`, `CommentAuthorRef`, `CommentCoordinatorEvent`, `CommentCoordinatorOptions`, `CommentListResult`, `CommentMessage`, `CommentMutation`, `CommentMutationRequest`, `CommentMutationResponse`, `CommentThread`, `VersionedCommentEvent`, `PresenceActor`, `PresenceCoordinatorEvent`, `PresenceCoordinatorOptions`, `PresenceMessage`, `PresencePrivacyOptions`, `PresenceTransport` |
| Rebase | `rebaseDocumentOperations`, and the types `DocumentRebaseResult`, `RebaseConflict`, `RebaseConflictCode` |

The persistence contract stays in `@sheetwrite/core`: `PersistenceAdapter`,
`MemoryPersistenceAdapter`, `PendingCommit`, `VersionedOperation`,
`SyncMutationRecord`, `RemoteOperationSource` and `grid.applyRemoteOperations`.
`IndexedDbPendingCommitStorage` stays in `@sheetwrite/core/browser`.
