---
"@sheetwrite/core": minor
---

`SheetwriteStore#cellValues(range)` reads the result of every cell in a range, row by row, as an iterator of `{ row, col, value }`. It reads 4,096 rows from the engine at a time as you iterate, so `.filter()`, `.map()` and `.take()` stop reading once they have enough:

```ts
// Before: one engine call per cell
const large = [];
for (let row = 0; row < rowCount && large.length < 10; row++) {
  const value = store.getCell({ sheet, row, col: 1 }).resolved;
  if (typeof value === "number" && value > 1_000) large.push(row);
}

// After
const large = store
  .cellValues({ sheet, start: { row: 0, col: 1 }, end: { row: rowCount - 1, col: 1 } })
  .filter((cell) => typeof cell.value === "number" && cell.value > 1_000)
  .take(10)
  .map((cell) => cell.row)
  .toArray();
```

On a million rows, a full column read takes about a quarter of the time of a `getCell` loop, and reading the first 100 rows reads only the first 4,096. An edit made while you iterate shows in the rows read after it, and the result can be read once. To copy a whole range into arrays, `getDataWindow` is faster.
