---
"@sheetwrite/core": minor
---

The grid asks again for rows whose `getRows` request failed: after 1, 2, 4, 8 and 16 seconds, as long as it still needs them. Before, rows could stay empty after a short outage until something repainted the grid, and a failing server got new requests on every repaint, such as each move of the selection.

- `datasource-error` has a new field `retryInMs`: the pause before the next try, or `null` when the grid does not ask again by itself. The event fires for each failed try.
- `grid.refresh()` asks at once for all failed rows, for example from a "Try again" button.
- An error with `retryable: false` is never tried again. Set `retry: false` on the datasource when `getRows` has its own retries.
- `loading-change` keeps `waiting: true` while a next try is planned.
- The new exported type `DataSourceErrorEvent` describes the event.
