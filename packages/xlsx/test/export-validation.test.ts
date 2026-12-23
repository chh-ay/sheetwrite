import { beforeAll, expect, it } from "bun:test";
import { resolve } from "node:path";

import {
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { unzipSync } from "fflate";

import { xlsxAddon } from "../src/index.js";
import { book, sheet } from "./workbook-fixtures.js";

const ROWS = 40;

/** A sheet of numbers and repeated text, large enough that a size limit can cut it anywhere. */
function workbook(): WorkbookSnapshot {
  return book([
    sheet(
      "s",
      "Data",
      Array.from({ length: ROWS }, (_, row) => [row, `text ${row % 3}`, row % 2 === 0]),
    ),
  ]);
}

/** What an export answers: the file's size, or the message it was refused with. */
async function outcome(input: WorkbookSnapshot | SheetwriteStore, limit: number): Promise<string> {
  const options = { resourceLimits: { maxTotalUncompressedBytes: limit } };
  return toXlsxWorkbook(input, options).then(
    (bytes) => `${bytes.byteLength} bytes`,
    (error: unknown) => (error instanceof Error ? error.message : String(error)),
  );
}

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

it("writes several files at once before core has an engine", () => {
  // In a process of its own, because the other tests load core's engine.
  const script = `
    import { sheetwriteWorkbookBackend as backend } from ${JSON.stringify(resolve(import.meta.dir, "../src/workbook.ts"))};
    const book = (rows) => ({ schemaVersion: 1, workbook: { activeSheet: "s" }, sheets: [{ id: "s", name: "S", order: 0,
      rowCount: rows, columns: [{ key: "a", header: "A", width: 80, type: "text" }], cells: [{ startRow: 0, startCol: 0, rowCount: rows, colCount: 1,
        cells: Array.from({ length: rows }, (_, row) => ({ rowOffset: row, colOffset: 0, value: { kind: "formula", src: "=ROW()*2" } })) }] }] });
    const alone = [];
    for (const rows of [1, 3000, 40]) alone.push((await backend.toXlsxWorkbook(book(rows))).length);
    const together = await Promise.all([1, 3000, 40].map((rows) => backend.toXlsxWorkbook(book(rows))));
    console.log(JSON.stringify([alone, together.map(({ length }) => length)]));`;
  const run = Bun.spawnSync([process.execPath, "-e", script], { cwd: import.meta.dir });
  expect(run.stderr.toString()).toBe("");
  const [alone, together] = JSON.parse(run.stdout.toString());
  expect(together).toEqual(alone);
});

it("refuses a file that is larger than a limit once it is unpacked", async () => {
  const store = SheetwriteStore.fromSnapshot(workbook());
  try {
    const parts = Object.values(unzipSync(await toXlsxWorkbook(store))).map(({ length }) => length);
    const sizes = {
      maxTotalUncompressedBytes: parts.reduce((sum, length) => sum + length, 0),
      maxEntryUncompressedBytes: Math.max(...parts),
    };

    for (const [resource, size] of Object.entries(sizes)) {
      const export_with = (limit: number) =>
        toXlsxWorkbook(store, { resourceLimits: { [resource]: limit } });
      expect((await export_with(size)).length).toBeGreaterThan(0);
      await expect(export_with(size - 1)).rejects.toMatchObject({
        code: "xlsx-resource-limit",
        message: expect.stringContaining(resource),
      });
    }
  } finally {
    store.dispose();
  }
});

it("refuses a caller's snapshot that reads a cell through a getter or holds a class instance", async () => {
  const through_getter = workbook();
  Object.defineProperty(through_getter.sheets[0]?.cells[0]?.cells[0], "value", {
    enumerable: true,
    get: () => ({ kind: "literal", value: 1 }),
  });
  const with_instance = workbook();
  Object.assign(with_instance.workbook, { defaultFont: new (class Font {})() });
  const limit = 1 << 20;

  expect(await outcome(workbook(), limit)).toEndWith(" bytes");
  expect(await outcome(through_getter, limit)).toContain("invalid workbook snapshot");
  expect(await outcome(with_instance, limit)).toContain("invalid workbook snapshot");
});
