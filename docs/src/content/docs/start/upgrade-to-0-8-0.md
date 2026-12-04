---
title: Upgrade to 0.8.0
description: Move the sync, collaboration and rebase imports to @sheetwrite/core/sync, and createRibbon and createToolbar to their own entry points.
---

Each section lists what changed in 0.8.0 and what replaces it. "Before" code
is 0.7 code, and "after" code is 0.8.0 code.

## Update packages together

Install 0.8.0 for every `@sheetwrite/*` package that you use. Packages from
different versions are not supported together.

| 0.7 | 0.8.0 |
| --- | --- |
| `import { SyncCoordinator } from "@sheetwrite/core"` | `import { SyncCoordinator } from "@sheetwrite/core/sync"` |
| `import { createRibbon } from "@sheetwrite/core/shell"` | `import { createRibbon } from "@sheetwrite/core/shell/ribbon"` |
| `import { createToolbar } from "@sheetwrite/core/shell"` | `import { createToolbar } from "@sheetwrite/core/shell/toolbar"` |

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

## `createRibbon` and `createToolbar` move to their own entry points

`createRibbon` and `RibbonOptions` move from `@sheetwrite/core/shell` to
`@sheetwrite/core/shell/ribbon`. `createToolbar` and `ToolbarOptions` move to
`@sheetwrite/core/shell/toolbar`. Nothing else about them changes.
`createSpreadsheetShell` and the other shell pieces stay in
`@sheetwrite/core/shell`.

The shell loads the ribbon and the toolbar only when it shows them. Core's
published JavaScript now comes in a few bundled files instead of one per
module, and an entry point that re-exported them would load them with every
shell.

```ts compile title="Import the ribbon and the toolbar from their entry points"
import type { Grid } from "@sheetwrite/core";
import { createRibbon } from "@sheetwrite/core/shell/ribbon";
import { createToolbar } from "@sheetwrite/core/shell/toolbar";

export function mountChrome(grid: Grid, ribbonHost: HTMLElement, toolbarHost: HTMLElement) {
  return [createRibbon(ribbonHost, grid), createToolbar(toolbarHost, grid)];
}
```
