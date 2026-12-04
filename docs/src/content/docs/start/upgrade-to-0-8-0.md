---
title: Upgrade to 0.8.0
description: Move the sync, collaboration and rebase imports to @sheetwrite/core/sync and the chart drawing imports to @sheetwrite/charts/svg, and get English error messages in production with errorMessagesAddon().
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

## Error messages carry ids; production browser builds leave out the English text

Every error Sheetwrite writes has a stable `messageId`, such as
`"addon-listed-twice"`, beside its `code`. The [errors
reference](/docs/reference/errors/) lists every id with its English text.

The English texts load where the bundler resolves the `development` export
condition (Vite, webpack and Next do in development), and always in Node and
Bun. A production browser build leaves them out, and an error's `message`
reads `Sheetwrite error <id> <parameters>: <link to the id>`.

| 0.7 | 0.8.0 |
| --- | --- |
| `error.message` is English text everywhere | English in development, Node and Bun; the id, parameters and a link in a production browser build |
| | `error.messageId` names the message; `toJSON()` includes it |

Code that branches on `error.code` needs no change. Code that shows or
matches `error.message` in a production browser build should use `code`, or
install `errorMessagesAddon()` to get the English text back. Errors thrown
before `initSheetwrite` installs the add-on keep the id form.

```ts compile title="Install the English error messages in production"
import { initSheetwrite } from "@sheetwrite/core";
import { errorMessagesAddon } from "@sheetwrite/core/error-messages";

await initSheetwrite({ addons: [errorMessagesAddon()] });
```

`SheetwriteError` and its subclasses still accept a text message, so an
adapter that throws `new PersistenceError("not-found", "…")` needs no change.
