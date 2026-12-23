import { beforeAll, describe, expect, test } from "bun:test";

import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import { initSheetwrite, openCsv, SheetwriteStore } from "../src/index.js";
import type { Workbook } from "../src/types.js";

const WORKBOOK: Workbook = {
  activeSheet: "s",
  sheets: [{ id: "s", name: "Data", rowCount: 2, columns: [] }],
};

beforeAll(async () => {
  await initSheetwrite();
});

/** A document as an app without type checks opens it. */
function open(limits: object): void {
  using store = new SheetwriteStore(WORKBOOK);
  const snapshot = store.exportSnapshot();
  SheetwriteStore.fromSnapshot(snapshot, { snapshotResourceLimits: limits }).dispose();
}

describe("a limit that does not exist is refused, so no app loses its protection unnoticed", () => {
  test.each(["maxDenseCells", "maxLocalPagedCells", "maxLogicalCellsPerSheet"])(
    "%s names the limit that replaces it",
    (removed) => {
      expect(() => open({ [removed]: 1_000 })).toThrow("Set maxFilledCells instead");

      using store = new SheetwriteStore(WORKBOOK);
      const checked = validateWorkbookSnapshot(store.exportSnapshot(), {
        resourceLimits: { [removed]: 1_000 },
      });
      expect(checked).toMatchObject({
        ok: false,
        errors: [{ path: `options.resourceLimits.${removed}`, code: "invalid-value" }],
      });
    },
  );

  test("a misspelled limit of a document names the real ones", () => {
    expect(() => open({ maxSheet: 3 })).toThrow("maxSheets");
  });

  test("a misspelled limit of a transaction", () => {
    const limits: object = { maxOperation: 3 };
    expect(
      () => new SheetwriteStore(WORKBOOK, undefined, { transactionResourceLimits: limits }),
    ).toThrow("maxOperations");
  });

  test("a misspelled limit of a CSV file", async () => {
    const limits: object = { maxRow: 3 };
    await expect(openCsv("a\nb", { limits })).rejects.toThrow("maxRows");
  });
});
