---
title: Datasources
description: Load rows from your server as the user scrolls, page by page, instead of loading the whole sheet up front.
---

```ts prelude="core" partial="requires a workbook and host-provided datasource" title="Mount a paged datasource"
createGrid(host, {
  workbook,
  datasource,
  datasourceStorage: { mode: "paged" },
});
```

<div class="sw-grid-result" data-caption="Result: A1:D2 after your server returns the two product rows">

| Notebook | 3 | 8 | **$24.00** |
| --- | --- | --- | --- |
| Pen | 5 | 2 | **$10.00** |

</div>

For this result, the workbook columns are `label`, `quantity`, `price`, and `total`, in that order. Your endpoint returns `[{ "label": "Notebook", "quantity": 3, "price": 8 }, { "label": "Pen", "quantity": 5, "price": 2 }]`. The adapter below supplies the formula and bold currency style for each total; D1 evaluates `=B1*C1`.

**Try it live:** [Performance showcase](/showcases/performance/) — move through a million rows loaded page by page and watch which pages the grid requests and keeps. Its data source runs in the page, not on a remote server.

Start with the element and setup in [Your first grid](/docs/start/first-grid/), and pass `datasource` instead of `data`. A `DataSource` loads the pages of rows the user can see, and a page request can be cancelled, so the grid never needs the whole sheet in memory. The HTTP endpoint and its backing data remain your responsibility.

<details>
<summary>Data source setup — requires your server endpoint</summary>

```ts prelude="core" partial="requires a server endpoint and workbook" title="Paged datasource with formulas and styles"
import type { DataSource, RowData } from "@sheetwrite/core";

interface ApiRow {
  label: string;
  quantity: number;
  price: number;
}

const datasource: DataSource = {
  capabilities: { columns: "windowed" },
  async getRows({ sheet, start, end, columns, signal, revision }) {
    const response = await fetch(
      `/sheets/${encodeURIComponent(sheet)}?start=${start}&end=${end}`,
      { signal },
    );
    if (!response.ok) throw new Error(`Datasource request failed: ${response.status}`);
    const records = (await response.json()) as ApiRow[];
    return {
      start,
      columns,
      revision: response.headers.get("etag") ?? revision,
      rows: records.map((record, index) => {
        const row = start + index + 1;
        const cells: RowData = {
          label: record.label,
          quantity: record.quantity,
          price: record.price,
          total: {
            value: { kind: "formula", src: `=B${row}*C${row}` },
            style: { numberFormat: "$#,##0.00", bold: true },
          },
        };
        // Return exactly the column runs the grid asked for.
        return Object.fromEntries(
          columns.flatMap((band) => band.keys.map((key) => [key, cells[key] ?? null])),
        );
      }),
    };
  },
};

createGrid(host, {
  workbook,
  datasource,
  datasourceStorage: { mode: "paged" },
});
```

</details>

The grid requests rows only for the visible window. The endpoint must return records for the requested row interval; this example selects the requested column runs before returning each page to the grid.

## Requests and pages

Each request covers the rows in view at that moment, and a newer request cancels it. A page can carry formulas and styles, not only values.

| Field | Where | Meaning |
| --- | --- | --- |
| `capabilities.columns` | `DataSource` | `"windowed"` loads only the requested column runs. `"full-width"` loads every column; it does not scale horizontally. |
| `start` / `end` | request | Inclusive first row and exclusive end row. |
| `columns` | request and page | Exact visible, frozen, or prefetched column runs. Each run has `start`, exclusive `end`, and the stable column `keys`. |
| `signal` | request | Aborted when the request is no longer needed. Stop work when it aborts. |
| `revision` | request and page | The request carries a number; a page may return a string or number revision. |
| `rows` | page | Each value is a plain value, a `CellValue` object, or a `{ value: CellValue, style?: CellStyle }` wrapper. |

## Storage

| `datasourceStorage` field | Default | Effect |
| --- | --- | --- |
| `mode` | `"dense"` | `"paged"` allocates power-of-two row chunks only for loaded or locally edited areas. |
| `chunkRows` | 4,096 | Paged row chunk size, normalized to a power of two. |
| `cacheBytes` | 32 MiB | Per-sheet budget for clean cached chunks. Dirty chunks remain pinned until acknowledgement. |
| `dirtyCellLimit` | 1,000,000 | How many changed cells a paged sheet holds until your app confirms that they are saved. |

Full-sheet queries and exports report incomplete data until all required pages are loaded. `Store.queryCapability(sheet)` and `getCellLoadState(addr)` expose that state. Default chunk and cache values and eviction behavior are also listed in [Compatibility and limits](/docs/reference/compatibility-limits/#rendering-interaction-and-paged-data).

Before its rows arrive, a cell shows a static placeholder bar in both storage modes, and the grid emits `loading-change` while the rows it shows wait on `getRows`. [Loading states and skeletons](/docs/frameworks/lifecycle/#loading-states-and-skeletons) shows how unloaded cells look and read, how to size the host and show a skeleton before the grid mounts, and how to follow load state.

## When too many changes wait to be saved

A paged sheet keeps each changed cell until your app confirms that it is saved. An edit that would keep more than `dirtyCellLimit` of them changes nothing. The grid says why in a notice, and `mutation-rejected` carries an issue of kind `resource-limit` with `resource: "paged-dirty-cells"` and the limit in `max`. The same edit works again once enough changes are saved.

Undo and redo always work, also when the sheet is full. They write back what the undo list holds, for example all cells of rows that were removed, so a sheet can hold more than the limit for a while.

## Rows the user has inserted, removed or moved

`getRows` always answers with the rows as your server has them. As long as such a change isn't saved, the row numbers in the grid and on the server differ. With [`SyncCoordinator`](/docs/features/collaboration/) you don't have to do anything about it:

- The grid asks with the server's row numbers and shows the answer where those rows are now.
- While the change is being saved, the grid asks for no rows, because an answer could contain it or not. It asks again as soon as the save is answered.

If your app saves without `SyncCoordinator`, the grid can't know what your server already has. It asks with its own row numbers, so save such a change before you answer the next `getRows`, or apply it to the rows that you return. The same goes for cut cells and sorts: after someone else moves cells, the grid asks for them again, and an answer without your user's change would replace it.

## Editing cells that are still loading

The grid does not change a cell before its rows arrive: undo could not put back a value it never read, and your server would receive a blank instead. Typing, pasting, filling, clearing, formatting, merging, moving and sorting over such a cell change nothing. The grid says why beside the active cell, or in a notice when the cells are elsewhere. Copying cells that are still loading is refused the same way.

`grid.applyTransaction` returns `status: "rejected"` with an issue of kind `incomplete-data`. Its `ranges` name the cells to wait for, at most 64 ranges. Load them, then apply the same transaction again:

```ts prelude="core" partial="requires a mounted grid with a datasource" title="Wait for the cells an edit needs"
import type { DocumentOp, Range } from "@sheetwrite/core";

async function applyOnceLoaded(
  patches: DocumentOp[],
  load: (ranges: Range[]) => Promise<void>,
) {
  const result = grid.applyTransaction({ patches });
  if (result.status !== "rejected") return result;
  const missing = result.issues.flatMap((issue) =>
    issue.kind === "incomplete-data" ? issue.ranges : [],
  );
  if (missing.length === 0) return result;
  await load(missing);
  return grid.applyTransaction({ patches });
}
```

- Rows, columns and sheets that the user adds are blank and can be edited at once.
- Deleting a sheet with cells that are still loading is allowed. As in Excel, it cannot be undone, and it clears the undo history. Delete in the sheet tab menu says so and asks first; `grid.removeSheet` does not ask.
- `store.applyTransaction` has no undo, so it still writes values into cells that are not loaded. For such a cell, `oldValue` of the change is `null`.

## Cells that visible formulas read

A visible formula can read cells outside the visible window. For example, a variance column can read a plan column far to the right. The grid asks the engine which same-sheet cells the painted formulas read, also through other formulas, and requests those cells with the window. This includes frozen bands, overscan, and merge anchors reached by the paint plan. The formula then resolves instead of staying `#GETTING_DATA`.

- One shared 32,768-cell budget bounds dependency loading across these roots. A whole-column read does not load the full column in one window.
- The painted cells and their bounded dependency closure stay protected from clean-cache eviction while visible.
- Bulk reads such as exports and search use separate, transient protection. They do not replace the viewport's pins.
- Reads from other sheets are not loaded this way. Return those values from the datasource, or keep that sheet dense.

## Prefetch while scrolling

The grid requests rows ahead of the scroll before they come into view. It measures how fast the view moves, averaged over the last 100 ms, and how long your `getRows` takes (the 90th percentile of recent requests).

- The lookahead covers the distance the view travels during one fetch, plus one view. It grows on a slow datasource and shrinks as a fling slows down. Slow wheel scrolling looks one view ahead.
- When the view scrolls across columns of a `"windowed"` datasource, the grid also requests the columns ahead, for the visible rows.
- During a fast fling or a scrollbar drag the view passes the rows next to it before a request could return. The grid requests the rows where the view will be when the request returns instead, and aborts requests for rows it has already passed.
- On a paged sheet, prefetched cells stay within the `cacheBytes` budget left beside the visible cells.

## When a request fails

When `getRows` throws, rejects or returns a malformed page, the grid emits `datasource-error` and asks for the same rows again after 1, 2, 4, 8 and 16 seconds, as long as it still needs them. Repaints and selection changes in between do not send more requests; scrolling asks only for rows that newly come into view or into the prefetch range. After the last try the rows are given up.

- The event's `retryInMs` is the pause before the next try, or `null` when the grid does not ask again by itself. Show a "Try again" button then.
- `grid.refresh()` asks at once for all failed rows. Rows that were given up are also asked for when the user scrolls away and comes back.
- For a failure that will not go away, such as a missing permission, throw an error with `retryable: false`.
- Set `retry: false` on the datasource when `getRows` has its own retries.
- While a next try is planned, the rows still count as loading for `loading-change`.

```ts prelude="core" partial="requires a mounted grid with a datasource" title="Offer another try"
const banner = document.querySelector<HTMLElement>("#load-error");
const try_again = document.querySelector<HTMLButtonElement>("#try-again");

grid.on("datasource-error", ({ retryInMs }) => {
  if (banner && retryInMs === null) banner.hidden = false;
});
try_again?.addEventListener("click", () => {
  if (banner) banner.hidden = true;
  grid.refresh();
});
```

## Edge cases and limits

- Formulas, references and styles that arrive in a page do not emit change events.
- A short page marks only the returned rows loaded. A page without any of the requested rows is asked for once more, then reported as an error and not tried again.
- Resetting or destroying the grid aborts outstanding requests.
- A late page never overwrites a cell edited after that request began.

## See also

- [Grid options and presentation](/docs/features/grid/options-and-presentation/)
- [Events](/docs/reference/events/)
- [Compatibility and limits](/docs/reference/compatibility-limits/#rendering-interaction-and-paged-data)
- Generated [`DataSource`](/docs/api/core/data-source/), [`DataSourceRequest`](/docs/api/core/data-source-request/), [`DataSourcePage`](/docs/api/core/data-source-page/) and [`DataSourceStorageOptions`](/docs/api/core/data-source-storage-options/) contracts
