import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import type { Column, WorkbookSnapshot } from "../src/types.js";
import {
  fromXlsxTable,
  fromXlsxWorkbook,
  toXlsxTable,
  toXlsxWorkbook,
} from "../src/xlsx-bridge.js";
import {
  setXlsxTableExportBackend,
  setXlsxTableImportBackend,
  setXlsxWorkbookBackend,
} from "../src/xlsx-slots.js";
import { keepXlsxSlots } from "./fixtures.js";

let restore_xlsx_slots = keepXlsxSlots();
beforeEach(() => {
  restore_xlsx_slots = keepXlsxSlots();
});

afterEach(() => {
  restore_xlsx_slots();
});

beforeAll(async () => {
  await initSheetwrite();
});

const columns: Column[] = [
  { key: "a", header: "A", width: 80, type: "text" },
  { key: "b", header: "B", width: 80, type: "number" },
];

const snapshot: WorkbookSnapshot = {
  schemaVersion: 1,
  workbook: { activeSheet: "s" },
  sheets: [{ id: "s", name: "S", order: 0, rowCount: 1, columns, cells: [] }],
};

function store(): SheetwriteStore {
  return new SheetwriteStore({
    activeSheet: "s",
    sheets: [
      { id: "s", name: "S", rowCount: 1, columns: columns.map((column) => ({ ...column })) },
    ],
  });
}

describe("XLSX calls", () => {
  it("report a missing optional backend through stable error fields", async () => {
    using source = store();
    setXlsxTableExportBackend(null);
    setXlsxTableImportBackend(null);
    setXlsxWorkbookBackend(null);
    const calls: [Promise<unknown>, string, string][] = [
      [toXlsxTable(source.getWorkbook(), source), "xlsx-export", "toXlsxTable"],
      [fromXlsxTable(new Uint8Array()), "xlsx-import", "fromXlsxTable"],
      [toXlsxWorkbook(snapshot), "xlsx-export", "toXlsxWorkbook"],
      [fromXlsxWorkbook(new Uint8Array()), "xlsx-import", "fromXlsxWorkbook"],
    ];
    for (const [call, operation, function_name] of calls) {
      await expect(call).rejects.toMatchObject({
        code: "optional-backend-unavailable",
        operation,
        context: { backend: "xlsx", functionName: function_name },
      });
    }
  });

  it("reject with an abort's reason, not a wrapped failure, before and during the backend call", async () => {
    const late_failure = new TypeError("backend stream closed");
    let calls = 0;
    let abort_during_call: (() => void) | undefined;
    const fail_after_abort = async (): Promise<never> => {
      calls += 1;
      abort_during_call?.();
      throw late_failure;
    };

    setXlsxWorkbookBackend({
      name: "abort-test",
      toXlsxWorkbook: fail_after_abort,
      fromXlsxWorkbook: fail_after_abort,
    });

    setXlsxTableExportBackend({ name: "abort-test", toXlsxTable: fail_after_abort });
    setXlsxTableImportBackend({ name: "abort-test", fromXlsxTable: fail_after_abort });
    using source = store();
    const xlsx_calls = [
      (signal: AbortSignal) => toXlsxWorkbook(snapshot, { signal }),
      (signal: AbortSignal) => fromXlsxWorkbook(new Uint8Array(0), { signal }),
      (signal: AbortSignal) => toXlsxTable(source.getWorkbook(), source, { signal }),
      (signal: AbortSignal) => fromXlsxTable(new Uint8Array(0), { signal }),
    ];

    for (const call of xlsx_calls) {
      const early = new AbortController();
      early.abort(new Error("aborted before the call"));
      await expect(call(early.signal)).rejects.toBe(early.signal.reason);

      const during = new AbortController();
      const reason = new Error("aborted during the call");
      abort_during_call = () => during.abort(reason);
      await expect(call(during.signal)).rejects.toBe(reason);
      abort_during_call = undefined;
    }

    expect(calls).toBe(xlsx_calls.length);
  });

  it("give a backend that isn't Sheetwrite's a snapshot with all cells", async () => {
    using source = store();
    const value = { kind: "literal", value: "kept" } as const;
    source.applyTransaction({
      patches: [{ op: "set", addr: { sheet: "s", row: 0, col: 0 }, value }],
    });
    const received: WorkbookSnapshot[] = [];
    setXlsxWorkbookBackend({
      name: "another",
      toXlsxWorkbook: async (given) => {
        received.push(given);
        return new Uint8Array();
      },
      fromXlsxWorkbook: async () => snapshot,
    });

    await toXlsxWorkbook(source);
    const cells = received[0]?.sheets[0]?.cells.flatMap((block) => block.cells);
    expect(cells?.map((cell) => cell.value)).toEqual([value]);
  });
});
