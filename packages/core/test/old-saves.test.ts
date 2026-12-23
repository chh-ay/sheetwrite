import { beforeAll, expect, spyOn, test } from "bun:test";

import { deflateSync } from "fflate";

import overlapping from "../../../test/fixtures/overlapping-merges-by-0.8.1.json" with { type: "json" };
import saved from "../../../test/fixtures/saved-by-0.8.1.json" with { type: "json" };
import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import {
  HistoryArchive,
  HistoryDiffFlag,
  type HistoryPutRequest,
  MemoryHistoryStorage,
} from "../src/history-archive.js";
import { initSheetwrite, type PendingCommit, SheetwriteStore } from "../src/index.js";
import { upgradeOldCommit } from "../src/old-saves.js";
import type { Column } from "../src/types/cell.js";
import type {
  DocumentOp,
  SheetSnapshot,
  Workbook,
  WorkbookSnapshot,
} from "../src/types/document.js";
import type { Style } from "../src/types/style.js";

/**
 * The published 0.8.1 packages wrote the file: one edit for each kind of object
 * that they can save. `history` holds the requests to a history's storage while the
 * edits are made, `checkpoint` those of a history that starts with the finished
 * workbook, and `queue` the edits as they wait for a server.
 */
const { documentId: document_id, versionId: version_id, snapshot, history, queue } = saved;

beforeAll(async () => {
  await initSheetwrite();
});

/** The lists of a sheet that 0.8.1 wrote with one `range` for each entry. */
interface OldSheet {
  id: string;
  /** All `number` or `general`, which need no number format today. */
  columns: { type: string }[];
  conditionalFormats?: object[];
  hyperlinks?: { id: string; range: unknown; style?: unknown }[];
  protectedRanges?: { id: string; range: unknown }[];
}

const by_id = <T extends { id: string }>(list: readonly T[] = []) =>
  [...list].sort((left, right) => (left.id < right.id ? -1 : 1));

/** The saved workbook with `ranges`, without column types, and with everything else as it was. */
function in_todays_form(): unknown {
  const sheets = (snapshot.sheets as OldSheet[]).map((sheet) => ({
    ...sheet,
    // The rule of the file makes text bold.
    ...(sheet.conditionalFormats && {
      conditionalFormats: sheet.conditionalFormats.map((rule) => ({
        ...rule,
        style: { font: { bold: true } },
      })),
    }),
    columns: sheet.columns.map(({ type: _type, ...column }) => column),
    ...(sheet.hyperlinks && {
      hyperlinks: by_id(sheet.hyperlinks).map(({ range, style: _style, ...link }) => ({
        ...link,
        ranges: [range],
      })),
    }),
    ...(sheet.protectedRanges && {
      protectedRanges: by_id(sheet.protectedRanges).map(({ range, ...kept }) => ({
        ...kept,
        ranges: [range],
      })),
    }),
  }));

  const plain_style = { alignment: { vertical: "center" } };
  return { ...snapshot, workbook: { ...snapshot.workbook, plainStyle: plain_style }, sheets };
}

function open(input: unknown): SheetwriteStore {
  const checked = validateWorkbookSnapshot(input);
  if (!checked.ok) throw new Error(JSON.stringify(checked.errors));

  return SheetwriteStore.fromSnapshot(checked.value, { protectionResolver: () => "allow" });
}

const without_version = ({ version: _version, documentId: _id, ...rest }: WorkbookSnapshot) => rest;

test("a workbook that 0.8.1 saved opens with everything in it", () => {
  const before = structuredClone(snapshot);

  const again = open(snapshot).exportSnapshot();

  expect(without_version(again)).toEqual(without_version(in_todays_form() as WorkbookSnapshot));
  expect(snapshot).toEqual(before);
});

/** Bytes are in the file as `{ "base64": "…" }`. */
function with_bytes(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(with_bytes);
  if (typeof value !== "object" || value === null) return value;
  if ("base64" in value) return Uint8Array.from(Buffer.from(String(value.base64), "base64"));

  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, with_bytes(item)]));
}

const objects_of = ({
  id,
  hyperlinks,
  protectedRanges: protected_ranges,
  notes,
  merges,
}: SheetSnapshot) => ({
  id,
  hyperlinks,
  protectedRanges: protected_ranges,
  notes,
  merges,
});

test.each([
  ["recorded edits", history, version_id],
  ["a whole workbook", saved.checkpoint, saved.checkpointVersionId],
])("a version history of 0.8.1 with %s can be read", async (_what, requests, id) => {
  const storage = new MemoryHistoryStorage();
  for (const request of requests) await storage.put(with_bytes(request) as HistoryPutRequest);
  const archive = await HistoryArchive.open({ documentId: document_id, storage });

  const version = await archive.readVersion(id);

  expect(version.sheets.map(objects_of)).toEqual(
    (in_todays_form() as WorkbookSnapshot).sheets.map(objects_of),
  );
});

test("a version that 0.8.1 saved can be compared with one saved today", async () => {
  const storage = new MemoryHistoryStorage();
  for (const request of history) await storage.put(with_bytes(request) as HistoryPutRequest);
  const archive = await HistoryArchive.open({ documentId: document_id, storage });
  const [newest] = (await archive.listVersions()).versions;
  const { revision, time } = newest!;
  const operations: DocumentOp[] = [
    {
      op: "set",
      addr: { sheet: "data", row: 0, col: 0 },
      value: { kind: "literal", value: "new" },
    },
    {
      op: "clearRange",
      range: { sheet: "data", start: { row: 1, col: 1 }, end: { row: 1, col: 1 } },
      contents: true,
    },
    {
      op: "set",
      addr: { sheet: "third", row: 4, col: 0 },
      value: { kind: "formula", src: "=1+1" },
    },
  ];
  const store = open(snapshot);
  expect(store.applyTransaction({ patches: operations }, { source: "remote" }).status).toBe(
    "applied",
  );
  await archive.record(
    {
      baseRevision: revision,
      revision: revision + 1,
      mutationId: "today",
      authorId: "bob",
      time: time + 1,
      operations,
    },
    () => ({ ...store.exportSnapshot(), documentId: document_id, version: revision + 1 }),
  );
  const today = await archive.saveVersion("Today", "bob", time + 2);

  const page = await archive.diffVersions({ from: version_id, to: today.id });

  const { sheet, row, col, flags } = page.cells;
  const changes = Array.from(flags, (flag, at) => [
    page.sheetIds[sheet[at]!],
    row[at],
    col[at],
    flag,
  ]);
  expect(changes).toEqual([
    ["data", 0, 0, HistoryDiffFlag.value],
    ["data", 1, 1, HistoryDiffFlag.removed],
    ["third", 4, 0, HistoryDiffFlag.added | HistoryDiffFlag.formula],
  ]);
  expect(page.details[1]).toMatchObject({ before: { value: 11 } });
});

test("edits that waited for a server in 0.8.1 can still be applied", () => {
  const store = open(saved.emptySnapshot);

  for (const commit of queue as unknown as PendingCommit[]) {
    const { operations } = upgradeOldCommit(commit);
    const result = store.applyTransaction({ patches: [...operations] }, { source: "remote" });
    expect(result.status).toBe("applied");
  }

  const { sheets } = store.exportSnapshot();
  expect(sheets.map(objects_of)).toEqual(
    (in_todays_form() as WorkbookSnapshot).sheets.map(objects_of),
  );
});

// Typing and dates have to work as before, and only a number format decides them now.
test.each([
  [{ type: "text" }, "@"],
  [{ type: "date" }, "m/d/yyyy"],
  [{ type: "date", numberFormat: "yyyy-mm-dd" }, "yyyy-mm-dd"],
  [{ type: "currency", numberFormat: "$0" }, "$0"],
  [{ type: "general" }, undefined],
])("a column that 0.8.1 saved with %j has the number format %p", (fields, format) => {
  const column = { key: "a", header: "A", width: 80 };
  const operations = [
    { op: "addColumns", sheet: "s1", at: 1, columns: [{ ...column, ...fields }] },
  ];

  const [operation] = upgradeOldCommit({ operations }).operations;

  const [added] = operation?.columns ?? [];
  expect(added).toEqual({ ...column, ...(format && { numberFormat: format }) } as never);
});

const old_style = { bold: true, numberFormat: "0%" };
const old_column = { key: "rate", type: "number", numberFormat: "0.00", cellStyle: old_style };
const todays_column = {
  key: "rate",
  numberFormat: "0%",
  cellStyle: { font: { bold: true }, alignment: { vertical: "center" } },
};

test.each([
  ["addSheet", { sheet: { columns: [old_column] } }, { sheet: { columns: [todays_column] } }],
  ["addColumns", { columns: [old_column] }, { columns: [todays_column] }],
  [
    "setColumn",
    { col: 0, patch: { cellStyle: old_style } },
    { col: 0, patch: { cellStyle: todays_column.cellStyle, numberFormat: "0%" } },
  ],
  ["setColumn", { col: 0, patch: { width: 90 } }, { col: 0, patch: { width: 90 } }],
])("an old %s keeps the number format that the grid painted", (op, before, after) => {
  const commit = { operations: [{ op, ...before }] };

  expect(upgradeOldCommit<unknown>(commit)).toEqual({ operations: [{ op, ...after }] });
});

/**
 * Three columns that 0.8.1 saved: a filled one with a number format, a plain one, and one
 * with a number format alone. There, a cell's format lay over that of its column.
 */
const formatted_columns = [
  {
    key: "a",
    header: "A",
    width: 80,
    numberFormat: "0.00",
    cellStyle: { backgroundColor: "#ffcc00", italic: true },
  },
  { key: "b", header: "B", width: 80 },
  { key: "c", header: "C", width: 80, numberFormat: "0%" },
];

const with_cells = (cells: object[]) => ({
  schemaVersion: 1,
  workbook: { activeSheet: "s1" },
  sheets: [
    {
      id: "s1",
      name: "Sheet",
      order: 0,
      rowCount: 4,
      columns: formatted_columns,
      cells:
        cells.length === 0 ? [] : [{ startRow: 0, startCol: 0, rowCount: 4, colCount: 3, cells }],
    },
  ],
});

/** What the first row shows, by column. */
function looks_of(store: SheetwriteStore) {
  const view = store.getVisibleWindow("s1", { start: 0, end: 1 }, [0, 1, 2]);
  return Array.from(view.styleIds, (id) => view.styles[id]);
}

const bold_cells = [0, 1, 2].map((col) => ({
  rowOffset: 0,
  colOffset: col,
  value: { kind: "literal", value: 0.5 },
  style: { bold: true, fontSize: 16 },
}));
const painted = { bold: true, fontSize: 16, verticalAlign: "middle" as const };
const over_columns = [
  { ...painted, italic: true, backgroundColor: "#ffcc00", numberFormat: "0.00" },
  painted,
  { ...painted, numberFormat: "0%" },
];

test("cells of 0.8.1 look as they did there, with and without a format of their own", () => {
  const plain = open(with_cells([]));
  const formatted = open(with_cells(bold_cells));

  expect(looks_of(plain)).toEqual([
    { italic: true, backgroundColor: "#ffcc00", numberFormat: "0.00", verticalAlign: "middle" },
    { verticalAlign: "middle" },
    { numberFormat: "0%", verticalAlign: "middle" },
  ]);
  expect(looks_of(formatted)).toEqual(over_columns);
  // Saved again, it isn't an old workbook any more, and looks the same.
  expect(looks_of(open(formatted.exportSnapshot()))).toEqual(over_columns);
});

// Nothing checked a format in 0.8, so all of these were saved.
const unchecked_formats: [old: object, today: Style][] = [
  [{ backgroundColor: "#34d39924" }, { fill: { solid: "#e2f9f1" } }],
  [{ backgroundColor: "#0000", italic: true }, { font: { italic: true } }],
  [{ color: "#abc", bold: true }, { font: { color: "#aabbcc", bold: true } }],
  [{ color: "Red" }, { font: { color: "#ff0000" } }],
  [{ color: "rgb(1, 2, 3)" }, { font: { color: "#010203" } }],
  [{ color: "var(--ink)", italic: true }, { font: { italic: true } }],
  [
    { border: { top: { color: "rgba(0, 0, 0, 0.5)", width: 1 } } },
    { borders: { top: { style: "thin", color: "#808080" } } },
  ],
  [{ fontSize: 600 }, { font: { size: 409.55 } }],
  [{ fontSize: 0.5 }, { font: { size: 1 } }],
  [{ textRotation: 120.4 }, { alignment: { rotation: { degrees: 90 } } }],
  [{ indent: 1.6 }, { alignment: { indent: 2 } }],
];

test.each(unchecked_formats)("a workbook opens with the format %j", (old, today) => {
  const { alignment, ...rest } = today;
  const store = open(
    with_cells([{ rowOffset: 0, colOffset: 1, value: { kind: "literal", value: 1 }, style: old }]),
  );

  expect(store.getCell({ sheet: "s1", row: 0, col: 1 }).style).toEqual({
    ...rest,
    alignment: { ...alignment, vertical: "center" },
  });
});

test("a column of 0.8.1 with an empty format keeps its text in the middle", () => {
  const workbook = with_cells([]);
  const [sheet] = workbook.sheets;
  const store = open({
    ...workbook,
    sheets: [
      {
        ...sheet,
        columns: [
          { key: "a", header: "A", width: 80, cellStyle: {} },
          ...formatted_columns.slice(1),
        ],
      },
    ],
  });

  expect(looks_of(store)[0]).toEqual({ verticalAlign: "middle" });
});

const first_row = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 2 } };
const old_block = {
  rowCount: 1,
  colCount: 3,
  values: [0.5, 0.5, 0.5],
  styleTable: [{}, { bold: true, fontSize: 16 }],
  styleIds: [1, 1, 1],
};
const encoded = new TextEncoder().encode(JSON.stringify(old_block));

test.each<[string, object[]]>([
  [
    "set",
    bold_cells.map(({ colOffset: col, value, style }) => ({
      op: "set",
      addr: { sheet: "s1", row: 0, col },
      value,
      style,
    })),
  ],
  ["setRange", [{ op: "setRange", range: first_row, cells: bold_cells }]],
  ["setBlock", [{ op: "setBlock", range: first_row, block: old_block }]],
  [
    "restoreBlock",
    [
      {
        op: "restoreBlock",
        range: first_row,
        encoding: "deflate-json-v1",
        decodedBytes: encoded.length,
        data: Buffer.from(deflateSync(encoded)).toString("base64"),
      },
    ],
  ],
  [
    "setRangeStyle",
    [{ op: "setRangeStyle", range: first_row, style: { bold: true, fontSize: 16 } }],
  ],
])("a waiting %s of 0.8.1 gives cells the format that they had there", (_op, operations) => {
  const store = open(with_cells([]));

  const { operations: today } = upgradeOldCommit({ operations });
  const { status } = store.applyTransaction(
    { patches: today as DocumentOp[] },
    { source: "remote" },
  );

  expect(status).toBe("applied");
  expect(looks_of(store)).toEqual(over_columns);
});

const column: Column = { key: "rate", header: "Rate", width: 80, numberFormat: "0.00" };

test.each([
  [
    { cellStyle: { bold: true, numberFormat: "0%" } },
    "A column's number format is its numberFormat",
  ],
  [{ type: "number" }, "A column has no type"],
])("an app that still gives a column %j is told what to use", (old_fields, message) => {
  const workbook = (fields: object): Workbook => ({
    activeSheet: "s1",
    sheets: [{ id: "s1", name: "Sheet", rowCount: 1, columns: [{ ...column, ...fields }] }],
  });
  expect(() => new SheetwriteStore(workbook(old_fields))).toThrow(message);

  using store = new SheetwriteStore(workbook({}));
  const patch = old_fields as unknown as Partial<Column>;
  const result = store.applyTransaction({
    patches: [{ op: "setColumn", sheet: "s1", col: 0, patch }],
  });

  expect(result.status).toBe("rejected");
  expect(store.getWorkbook().sheets[0]!.columns[0]).toEqual(column);
});

/**
 * In 0.8.1, F10:G10 and B10:B13 were merged and column G was moved to B. It saved
 * the merges B10:G10 and C10:C13 and couldn't open the file again.
 */
test("a workbook that 0.8.1 saved with overlapping merges opens with the first one", () => {
  const warn = spyOn(console, "warn").mockImplementation(() => {});

  const again = SheetwriteStore.fromSnapshot(structuredClone(overlapping)).exportSnapshot();
  const warnings = warn.mock.calls.map(([text]) => text);
  warn.mockRestore();

  const [before] = overlapping.sheets;
  expect(again.sheets[0]!.merges).toEqual([before!.merges[0]!]);
  expect(again.sheets[0]!.cells).toEqual(before!.cells as SheetSnapshot["cells"]);
  expect(warnings).toEqual([
    "Sheetwrite repaired the opened workbook at sheets[0].merges[1]: The merge C10:C13 overlaps an earlier one and is left out.",
  ]);
  expect(validateWorkbookSnapshot(again)).not.toHaveProperty("repairs");
});
