---
title: Upgrade to 0.8.0
description: Move the sync, collaboration and rebase imports to @sheetwrite/core/sync, and the chart drawing imports to @sheetwrite/charts/svg.
---

Each section lists what changed in 0.8.0 and what replaces it. "Before" code
is 0.7 code, and "after" code is 0.8.0 code.

## Update packages together

Install 0.8.0 for every `@sheetwrite/*` package that you use. Packages from
different versions are not supported together.

| 0.7 | 0.8.0 |
| --- | --- |
| `import { SyncCoordinator } from "@sheetwrite/core"` | `import { SyncCoordinator } from "@sheetwrite/core/sync"` |
| `import { renderChartSvg } from "@sheetwrite/charts"` | `import { renderChartSvg } from "@sheetwrite/charts/svg"` |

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

## A cell write keeps the cell's style

A `set` operation without a `style` now keeps the cell's style, as entering a
value or formula does in Excel. In 0.7 it removed the style, so a formula
written over a `mmm yyyy` cell showed a serial such as `46023`. A `set` with a
`style` still replaces the cell's style. To remove it with the write, pass
`style: {}`.

| 0.7 | 0.8.0 |
| --- | --- |
| `{ op: "set", addr, value }` removes the style | `{ op: "set", addr, value }` keeps the style |
| | `{ op: "set", addr, value, style: {} }` removes the style |

`setRange` and `setBlock` still write each cell's style as given, as a full
Paste does. Operations saved or synced by 0.7 replay with the 0.8.0 meaning.

## Chart drawing moves to `@sheetwrite/charts/svg`

`renderChartSvg`, `createChartRenderer` and the types `ChartSize` and
`ChartSvgOptions` are no longer exported from `@sheetwrite/charts`. Import them
from `@sheetwrite/charts/svg`. Nothing else about them changes.

`chartsAddon()`, `createChartViewCache` and the chart types stay in
`@sheetwrite/charts`. An app that installs the add-on needs no change: the
add-on loads the drawing code when a grid first draws a chart. Before, a build
that imported the package root from two places, such as the add-on at startup
and `renderChartSvg` on a lazy route, could load the drawing code at startup
with some bundlers (Vite 8, for one). The root entry no longer holds it.

```ts compile title="Import chart drawing from its entry point"
import type { ChartView } from "@sheetwrite/charts";
import { renderChartSvg } from "@sheetwrite/charts/svg";

export function showChart(host: HTMLElement, view: ChartView) {
  host.replaceChildren(renderChartSvg(view, { width: 320, height: 200 }));
}
```

## Errors and issues carry stable message ids

Errors (`SheetwriteError`), validation issues (`DocumentValidationError`) and
mutation issues (`MutationIssue`) that Sheetwrite writes now carry a
`messageId`, such as `"addon-listed-twice"`, that names the exact failure. The
[errors reference](/docs/reference/errors/) lists every id. This is additive:
`code` and the English `message` are unchanged.
