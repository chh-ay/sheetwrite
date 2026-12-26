import { createGrid, type DataCell, type DataSource, type Grid } from "@sheetwrite/core";
import { onCleanup, onMount } from "solid-js";

declare global {
  interface Window {
    /** bench/src/interaction-bench.ts and billion-cells-fixture.spec.ts read the sheet here. */
    __sheetwriteScaleGrid?: Grid;
  }
}

const SHEET = "scale";
const ROWS = 1_000_000;
const COLUMNS = 1_000;
const MEBIBYTE = 1024 * 1024;

/** Every second column is a formula, so that a page of rows also brings some to calculate. */
function cell_at(row: number, column: number): DataCell {
  return column % 2 === 0
    ? (row * 31 + column * 17) % 100_000
    : { kind: "formula", src: `=A${row + 1}*${column}` };
}

const source: DataSource = {
  capabilities: { columns: "windowed" },
  async getRows({ start, end, columns }) {
    const rows = Array.from({ length: end - start }, (_, i) =>
      Object.fromEntries(
        columns.flatMap((band) =>
          band.keys.map((key, offset) => [key, cell_at(start + i, band.start + offset)]),
        ),
      ),
    );
    return { start, columns, rows };
  },
};

/** A sheet of a billion cells whose rows load as they come into view; `?small-cache` keeps 1 MiB of them. */
export function BillionCellsFixture() {
  let host: HTMLElement | undefined;
  onMount(() => {
    if (host === undefined) return;
    const removal = new AbortController();
    const cache = location.search === "?small-cache" ? MEBIBYTE : 32 * MEBIBYTE;
    void createGrid(host, {
      workbook: {
        activeSheet: SHEET,
        sheets: [
          {
            id: SHEET,
            name: "Sheet 1",
            rowCount: ROWS,
            columns: Array.from({ length: COLUMNS }, (_, column) => ({
              key: `c${column}`,
              header: "",
              width: 116,
            })),
          },
        ],
      },
      datasource: source,
      datasourceStorage: { mode: "paged", cacheBytes: cache },
      config: { toolbar: false, tabs: false },
      signal: removal.signal,
    }).then((grid) => {
      window.__sheetwriteScaleGrid = grid;
    });
    onCleanup(() => {
      removal.abort();
      window.__sheetwriteScaleGrid?.destroy();
    });
  });
  return <main ref={(element) => (host = element)} style={{ height: "640px" }} />;
}
