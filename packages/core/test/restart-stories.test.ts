import { afterEach, beforeAll, describe, expect, it, mock, spyOn } from "bun:test";

import { loadEngineFamilies } from "../src/engine.js";
import { initSheetwrite } from "../src/grid.js";
import { PageTurns } from "../src/page-turns.js";
import type { SheetwriteStore } from "../src/store.js";
import { StoreDataEngine } from "../src/store/data-engine.js";
import type { DocumentOp } from "../src/types/document.js";
import {
  area,
  AROUND_THE_CELLS,
  at,
  column,
  COLUMNS,
  deleteColumns,
  deleteRows,
  documentState,
  formula,
  openDocument,
} from "./full-document.js";

const STORIES = 40;
const EDITS_IN_STORY = 25;
const SHEETS = ["a", "b", "c"];

beforeAll(async () => {
  await initSheetwrite();
  await loadEngineFamilies(["memory"]);
});

afterEach(() => mock.restore());

/** Repeatable whole numbers below a limit. */
function random_numbers(seed: number): (limit: number) => number {
  let state = seed + 1;
  return (limit) => {
    state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
    return Math.floor((state / 2 ** 32) * limit);
  };
}

function random_edit(below: (limit: number) => number, step: number): DocumentOp[] {
  const sheet = SHEETS[below(SHEETS.length)]!;
  const [row, col] = [below(8), below(COLUMNS)];
  const number = { kind: "literal", value: step } as const;
  const edits: DocumentOp[][] = [
    [{ op: "set", addr: at(sheet, row, col), value: number }],
    [{ op: "set", addr: at(sheet, row, col), value: { kind: "literal", value: `text ${step}` } }],
    [formula(at(sheet, row, col), `=SUM(One!A1:B${row + 1})+${step}`)],
    [formula(at(sheet, 0, col), `=A${row + 2}&"${step}"`)],
    [{ op: "clearRange", range: area(sheet, row, 0, row + 2, col) }],
    [{ op: "addRows", sheet, at: row, count: 1 + below(3) }],
    [deleteRows(sheet, row)],
    [{ op: "moveRows", sheet, from: row, count: 1, to: below(8) }],
    [{ op: "addColumns", sheet, at: col, columns: [column(`new${step}`)] }],
    [deleteColumns(sheet, col)],
    [{ op: "removeSheet", sheet: SHEETS[1 + below(2)]! }],
    [
      { op: "set", addr: at("a", row, col), value: number },
      { op: "setNote", addr: at("a", row, col), text: `note ${step}` },
      { op: "addRows", sheet: "a", at: 0, count: 1 },
    ],
  ];
  return edits[below(edits.length)]!;
}

/** Edits and undoes in both workbooks alike. */
function pair_of_workbooks(below: (limit: number) => number) {
  const stopping = openDocument();
  const twin = openDocument();
  let step = 0;

  const edit_both = (): void => {
    step += 1;
    if (below(6) === 0) {
      for (const { controller } of [stopping, twin]) controller.undo();
      return;
    }

    const edit = random_edit(below, step);
    expect(stopping.edit(...edit)).toBe(twin.edit(...edit));
  };

  for (const { edit } of [stopping, twin]) edit(...AROUND_THE_CELLS);
  return { stopping, twin, edit_both };
}

/** Stops the engine in the middle of `run`; its store can't be read afterwards. */
function stop_during(run: () => void): void {
  const real = StoreDataEngine.prototype.applyPatches;
  const stop = spyOn(StoreDataEngine.prototype, "applyPatches").mockImplementation(function (
    this: StoreDataEngine,
    ...given
  ) {
    // Half a change is in its memory by now.
    Reflect.apply(real, this, given);
    throw new WebAssembly.RuntimeError("unreachable");
  });
  expect(run).toThrow();
  stop.mockRestore();
}

const lost_edit = (store: SheetwriteStore) => () =>
  store.applyTransaction({
    patches: [{ op: "addRows", sheet: "a", at: 0, count: 2 }, formula(at("a", 0, 0), "=1+1")],
  });

describe("a workbook made again after its engine stopped", () => {
  it("is the same as one that never stopped, whatever was edited while it was copied", async () => {
    let interrupted = 0;
    let finished = 0;

    for (let seed = 0; seed < STORIES; seed++) {
      const below = random_numbers(seed);
      const { stopping, twin, edit_both } = pair_of_workbooks(below);
      const { store } = stopping;
      await store.keepDocument();

      // By this clock every piece ends a turn, and somebody edits in some of the pauses.
      let now = 0;
      spyOn(performance, "now").mockImplementation(() => (now += 10));
      spyOn(PageTurns.prototype, "pause").mockImplementation(async () => {
        if (below(5) === 0) edit_both();
      });

      const stops_after = 1 + below(EDITS_IN_STORY);
      for (let count = 0; count < stops_after; count++) {
        edit_both();
        if (below(4) > 0) continue;

        const kept_before = Reflect.get(store, "kept");
        await store.keepDocument();
        if (Reflect.get(store, "kept") === kept_before) interrupted += 1;
        else finished += 1;
      }
      mock.restore();

      // The twin has the same engine, so it answers before that stops.
      const expected = documentState(twin.store);
      const next = random_edit(below, 1_000);
      const next_status = twin.store.applyTransaction({ patches: next }).status;
      const expected_next = documentState(twin.store);

      stop_during(lost_edit(store));
      expect(await store.restart(store.currentEpoch)).toEqual([]);
      expect(documentState(store), `story ${seed}`).toEqual(expected);

      expect(store.applyTransaction({ patches: next }).status).toBe(next_status);
      expect(documentState(store), `one edit after story ${seed}`).toEqual(expected_next);
      store.dispose();
    }

    // Both ways through a copy were tried.
    expect(interrupted).toBeGreaterThan(10);
    expect(finished).toBeGreaterThan(10);
  });
});
