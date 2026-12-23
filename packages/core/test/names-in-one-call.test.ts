import { beforeAll, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp, NamedRangeSnapshot, Workbook } from "../src/types/document.js";

beforeAll(async () => {
  await initSheetwrite();
});

function workbook(named_ranges: NamedRangeSnapshot[]): Workbook {
  const columns = [..."ab"].map((key) => ({
    key,
    header: key,
    width: 80,
    type: "general" as const,
  }));
  return {
    activeSheet: "a",
    sheets: [
      { id: "a", name: "Data", rowCount: 6, columns },
      { id: "b", name: "Other", rowCount: 2, columns },
    ],
    namedRanges: named_ranges,
  };
}

const controller_of = (store: SheetwriteStore) =>
  new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });

const formula = (row: number, src: string): DocumentOp => ({
  op: "set",
  addr: { sheet: "a", row, col: 0 },
  value: { kind: "formula", src },
});

test("a workbook's names load whatever their order, each scope with its own", () => {
  const cell = { row: 0, col: 1 };
  const store = new SheetwriteStore(
    workbook([
      { name: "Total", formula: "=Rate*Factor" },
      { name: "Factor", formula: "=10" },
      { name: "Rate", scope: "b", formula: "=7" },
      { name: "Rate", range: { sheet: "a", start: cell, end: cell } },
    ]),
  );
  store.applyTransaction({
    patches: [
      { op: "set", addr: { sheet: "a", ...cell }, value: { kind: "literal", value: 3 } },
      formula(0, "=Total"),
      { ...formula(0, "=Total"), addr: { sheet: "b", row: 0, col: 0 } } as DocumentOp,
    ],
  });

  expect(store.getCell({ sheet: "a", row: 0, col: 0 }).resolved).toBe(30);
  expect(store.getCell({ sheet: "b", row: 0, col: 0 }).resolved).toBe(70);
  store.dispose();
});

test("a workbook with a name the engine can't take says which one and why", () => {
  const names: NamedRangeSnapshot[] = [
    { name: "Fine", formula: "=1" },
    { name: "Lost", formula: "=Missing!A1" },
  ];
  expect(() => new SheetwriteStore(workbook(names))).toThrow(
    "invalid named range: Lost, because its formula doesn't parse, or refers to a sheet the workbook doesn't have",
  );
});

test("a commit skips a name the engine can't take, and undo and redo leave no trace of it", () => {
  const store = new SheetwriteStore(workbook([]));
  const controller = controller_of(store);
  const before = store.exportSnapshot();
  const name = (named_range: NamedRangeSnapshot): DocumentOp => ({
    op: "setNamedRange",
    namedRange: named_range,
  });

  controller.commit(
    [
      name({ name: "Twice", formula: "=Once*2" }),
      name({ name: "Lost", formula: "=Missing!A1" }),
      name({ name: "Once", formula: "=4" }),
      formula(0, "=Twice"),
      formula(1, "=Lost"),
    ],
    "api",
  );
  const after = store.exportSnapshot();
  const shown = () => [0, 1].map((row) => store.getCell({ sheet: "a", row, col: 0 }).resolved);
  expect(store.getWorkbook().namedRanges?.map((range) => range.name)).toEqual(["Twice", "Once"]);
  expect(shown()).toEqual([8, "#NAME?"]);

  controller.undo();
  expect(store.exportSnapshot()).toEqual(before);
  controller.redo();
  expect(store.exportSnapshot()).toEqual(after);
  expect(shown()).toEqual([8, "#NAME?"]);

  controller.destroy();
  store.dispose();
});

test("names read through a sheet come back when its rename and removal are undone", () => {
  const store = new SheetwriteStore(
    workbook([
      { name: "Rate", formula: "=7" },
      { name: "Uses", formula: "=Other!Rate+Other!Own" },
      { name: "Own", scope: "b", formula: "=8" },
    ]),
  );
  const controller = controller_of(store);
  const sources = ["=Other!Rate", "=Other!Own", "=Uses", "=IFERROR(Other!Rate,-1)"];
  controller.commit(
    sources.map((src, row) => formula(row, src)),
    "api",
  );

  const state = () => ({
    snapshot: store.exportSnapshot(),
    shown: sources.map((_, row) => {
      const cell = store.getCell({ sheet: "a", row, col: 0 });
      return cell.error ?? cell.resolved;
    }),
  });
  const states = [state()];
  const edits: DocumentOp[] = [
    { op: "renameSheet", sheet: "b", name: "Plan" },
    { op: "removeSheet", sheet: "b" },
  ];
  for (const edit of edits) {
    controller.commit([edit], "api");
    states.push(state());
  }

  const [original, renamed, removed] = states;
  expect(original?.shown).toEqual([7, 8, 15, 7]);
  expect(renamed?.shown).toEqual([7, 8, 15, 7]);
  expect(removed?.shown).toEqual(["#REF!", "#REF!", "#REF!", -1]);
  for (let round = 0; round < 2; round += 1) {
    controller.undo();
    expect(state()).toEqual(renamed!);
    controller.undo();
    expect(state()).toEqual(original!);
    controller.redo();
    expect(state()).toEqual(renamed!);
    controller.redo();
    expect(state()).toEqual(removed!);
  }

  controller.destroy();
  store.dispose();
});
