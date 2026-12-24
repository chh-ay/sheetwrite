// File > Open takes the check its backend's reader made of the snapshot, so the store does not
// prove every cell a second time. A plain snapshot still gets the full proof, however it reaches
// a store. The probe is a cell whose value is read through a getter, which the built check reads
// directly and the proof of data from outside refuses.

import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { gridFromSnapshot } from "../src/persistence.js";
import { CheckedSnapshot, checkBuiltWorkbookSnapshot } from "../src/snapshot-check.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid, WorkbookSnapshot, XlsxWorkbookBackend } from "../src/types.js";
import { openXlsxWorkbookFile } from "../src/xlsx-bridge.js";
import type { SnapshotCells } from "../src/xlsx-cells.js";
import { setXlsxWorkbookBackend } from "../src/xlsx-slots.js";
import { elementAdded, keepXlsxSlots, makeColumnarData, makeWorkbook } from "./fixtures.js";

const CELL = { sheet: "opened", row: 0, col: 0 };
const REFUSED = { code: "invalid-snapshot", context: { firstCode: "non-serializable" } };

/** A workbook of one cell, which holds `value`. */
function workbook(value: number): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "opened" },
    sheets: [
      {
        id: "opened",
        name: "Opened",
        order: 0,
        rowCount: 1,
        columns: [{ key: "value", header: "Value", width: 100 }],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 1,
            colCount: 1,
            cells: [{ rowOffset: 0, colOffset: 0, value: { kind: "literal", value } }],
          },
        ],
      },
    ],
  };
}

/** The check a reader makes of `snapshot`, as the XLSX backend's reader does. */
function check(snapshot: WorkbookSnapshot): CheckedSnapshot {
  const read = checkBuiltWorkbookSnapshot(snapshot);
  if (!read.ok) throw new Error(read.errors[0]?.message);
  return read.checked;
}

/** A backend whose read of every file ends in `last_step`. */
function backend(last_step: () => CheckedSnapshot): XlsxWorkbookBackend {
  return {
    name: "open-test",
    fromXlsxWorkbook: async () => workbook(0),
    toXlsxWorkbook: async () => new Uint8Array(),
    readCheckedFile: async () => last_step,
  };
}

/** Each way a host hands a snapshot to a store, as what it settles with. */
const HOST_LOADS: readonly [string, (input: WorkbookSnapshot) => Promise<unknown>][] = [
  [
    "SheetwriteStore.fromSnapshot",
    async (input) => {
      try {
        return SheetwriteStore.fromSnapshot(input).dispose();
      } catch (error) {
        return error;
      }
    },
  ],
  ["grid.importWorkbook", (input) => grid.importWorkbook(input).catch((error: unknown) => error)],
  [
    "createGrid with a snapshot",
    async (input) => {
      const other_host = document.createElement("div");
      try {
        return gridFromSnapshot(other_host, input).destroy();
      } catch (error) {
        return error;
      }
    },
  ],
];

let grid: Grid;
let host: HTMLDivElement;
let restore: () => void;
let restore_xlsx_slots: () => void;

/** Chooses a file in the picker File > Open shows and replaces the workbook; settles as the open does. */
async function open_file(): Promise<void> {
  const picker_added = elementAdded(host, 'input[type="file"]', HTMLInputElement);
  const opened = grid.actions.importXlsx();
  const picker = await picker_added;
  Object.defineProperty(picker, "files", {
    value: { item: () => new File(["xlsx"], "book.xlsx") },
  });
  const question_added = elementAdded(host, "dialog", HTMLDialogElement);
  picker.dispatchEvent(new Event("change"));
  const question = await question_added;
  question.querySelector<HTMLButtonElement>(".sheetwrite-dialog-default")?.click();
  await opened;
}

beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore_xlsx_slots = keepXlsxSlots();
  restore = installCanvasTestStubs();
  host = document.createElement("div");
  document.body.append(host);
  grid = buildGrid(host, { workbook: makeWorkbook(), data: makeColumnarData() });
});
afterEach(() => {
  grid.destroy();
  host.remove();
  restore();
  restore_xlsx_slots();
});

it("opens the snapshot its backend checked without checking it a second time", async () => {
  const opened = check(workbook(7));
  // A second check would refuse it for this.
  Object.assign(opened.snapshot, { schemaVersion: 99 });
  setXlsxWorkbookBackend(backend(() => opened));

  await open_file();

  expect(grid.store.getCell(CELL).resolved).toBe(7);
});

it.each(HOST_LOADS)(
  "checks a plain snapshot given to %s, also one File > Open has loaded",
  async (_name, load) => {
    const opened = check(workbook(7));
    setXlsxWorkbookBackend(backend(() => opened));
    await open_file();

    const [sheet] = opened.snapshot.sheets;
    if (!sheet) throw new Error("expected a sheet");
    sheet.rowCount = -1;
    expect(await load(opened.snapshot)).toBeInstanceOf(Error);
  },
);

it("refuses a backend's plain snapshot that holds a class instance", async () => {
  const font = new (class Font {})();
  const snapshot = { ...workbook(7), workbook: { activeSheet: "opened", defaultFont: font } };
  setXlsxWorkbookBackend({
    name: "open-test",
    fromXlsxWorkbook: async () => snapshot as WorkbookSnapshot,
    toXlsxWorkbook: async () => new Uint8Array(),
  });

  expect(await open_file().catch((error: unknown) => error)).toMatchObject(REFUSED);
  expect(grid.getActiveSheet()).not.toBe("opened");
});

it("frees the cells of the file when the open is cancelled after the read", async () => {
  const cancel = new AbortController();
  let freed = 0;
  const cells = { cells: { dispose: () => (freed += 1) } } as unknown as SnapshotCells;
  setXlsxWorkbookBackend({
    ...backend(() => check(workbook(7))),
    readCheckedFile: async () => {
      queueMicrotask(() => cancel.abort());
      return () => new CheckedSnapshot(workbook(7), 0, cells);
    },
  });

  const opened = openXlsxWorkbookFile(new File(["xlsx"], "book.xlsx"), { signal: cancel.signal });
  expect(await opened.catch((error: unknown) => error)).toBeInstanceOf(Error);
  expect(freed).toBe(1);
});
