import { beforeAll, expect, it } from "bun:test";

import {
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";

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

it("refuses a store's workbook at the size limit where it refuses the same snapshot", async () => {
  const store = SheetwriteStore.fromSnapshot(workbook());
  try {
    const exact_bytes = JSON.stringify(store.exportSnapshot()).length;

    for (const limit of [exact_bytes - 1, exact_bytes]) {
      expect(await outcome(store, limit)).toBe(await outcome(store.exportSnapshot(), limit));
    }
    expect(await outcome(store, exact_bytes - 1)).toContain(
      `Snapshot maxSerializedBytes limit ${exact_bytes - 1} exceeded`,
    );
    expect(await outcome(store, exact_bytes)).not.toContain("maxSerializedBytes");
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
