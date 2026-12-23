import { beforeAll, describe, expect, test } from "bun:test";

import { DocumentController, type ReportedStep } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { CellScalar } from "../src/types/cell.js";
import type { DocumentOp, Sheet } from "../src/types/document.js";

const ROWS = 12;
const SHEET = "a";

const type_number = (row: number, value: number): DocumentOp => ({
  op: "set",
  addr: { sheet: SHEET, row, col: 0 },
  value: { kind: "literal", value },
});
const insert_rows = (at: number, count: number): DocumentOp => ({
  op: "addRows",
  sheet: SHEET,
  at,
  count,
});
const cells = (from: number, to: number) => ({
  sheet: SHEET,
  start: { row: from, col: 0 },
  end: { row: to, col: 0 },
});
const move_cells = (from: number, to: number, target: number): DocumentOp => ({
  op: "moveCells",
  range: cells(from, to),
  to: { sheet: SHEET, row: target, col: 0 },
});
const merge_rows = (r0: number, r1: number): DocumentOp => ({
  op: "addMerge",
  sheet: SHEET,
  merge: { r0, c0: 0, r1, c1: 0 },
});
const delete_rows = (at: number, count: number): DocumentOp => ({
  op: "removeRows",
  sheet: SHEET,
  at,
  count,
});

/** One column that holds 1 to 12, not undoable, as a document that was just opened. */
function open_document() {
  const store = new SheetwriteStore({
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "A",
        rowCount: ROWS,
        columns: [{ key: "value", header: "Value", width: 80, type: "number" }],
      },
    ],
  });
  store.applyTransaction({
    patches: Array.from({ length: ROWS }, (_, row) => type_number(row, row + 1)),
  });
  const reported: ReportedStep[] = [];
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => {
      throw new Error(`Rejected: ${JSON.stringify(issues)}`);
    },
    onHistoryApplied: (_operations, step) => reported.push(step),
  });
  const values = () => {
    const row_count = store.getWorkbook().sheets[0]?.rowCount ?? 0;
    return Array.from(
      { length: row_count },
      (_, row) => store.getCell({ sheet: SHEET, row, col: 0 }).resolved,
    );
  };
  return {
    store,
    controller,
    reported,
    values,
    edit: (...operations: DocumentOp[]) => {
      expect(controller.commit(operations, "api").status).toBe("applied");
    },
    peer_edits: (operation: DocumentOp) => {
      expect(controller.applyRemoteOperations([operation]).status).toBe("applied");
    },
    close: () => {
      controller.destroy();
      store.dispose();
    },
  };
}

interface ModelRow {
  value: CellScalar;
  /** The user's own steps that hide it now: a delete, or the undo of its insert. */
  hidden: boolean;
  deleted_by_peer: boolean;
}

/** What one operation did, by the rows' identity instead of their numbers. */
type ModelOperation =
  | { kind: "type"; row: ModelRow; before: CellScalar; after: CellScalar }
  | { kind: "insert" | "delete"; rows: ModelRow[] };
type ModelStep = ModelOperation[];

/**
 * The sheet as a list in which deleted rows keep their place, so undo and redo
 * need no arithmetic on row numbers.
 */
class SheetModel {
  readonly rows: ModelRow[] = Array.from({ length: ROWS }, (_, row) => ({
    value: row + 1,
    hidden: false,
    deleted_by_peer: false,
  }));

  visible(): ModelRow[] {
    return this.rows.filter((row) => !row.hidden && !row.deleted_by_peer);
  }

  insert(at: number, count: number): ModelRow[] {
    const next = this.visible()[at];
    const added = Array.from({ length: count }, (): ModelRow => ({
      value: null,
      hidden: false,
      deleted_by_peer: false,
    }));
    this.rows.splice(next ? this.rows.indexOf(next) : this.rows.length, 0, ...added);
    return added;
  }

  apply(step: ModelStep, direction: "undo" | "redo"): void {
    for (const operation of direction === "undo" ? step.toReversed() : step) {
      if (operation.kind === "type") {
        operation.row.value = direction === "undo" ? operation.before : operation.after;
        continue;
      }
      const hides = (operation.kind === "delete") === (direction === "redo");
      for (const row of operation.rows) row.hidden = hides;
    }
  }

  /** The operation that `kind` makes at a visible row, applied here too. */
  edit(kind: ModelOperation["kind"], value: number, random: (below: number) => number) {
    const rows = this.visible();
    const at = random(rows.length);
    const count = 1 + random(Math.min(3, rows.length - at));
    const row = rows[at]!;
    if (kind === "type") {
      const change = { kind, row, before: row.value, after: value };
      row.value = value;
      return { change, operation: type_number(at, value) };
    }
    if (kind === "insert") {
      return { change: { kind, rows: this.insert(at, count) }, operation: insert_rows(at, count) };
    }
    const deleted = rows.slice(at, at + count);
    for (const gone of deleted) gone.hidden = true;
    return { change: { kind, rows: deleted }, operation: delete_rows(at, count) };
  }
}

/** A small repeatable random number generator (xorshift). */
function random_numbers(seed: number): (below: number) => number {
  let state = Math.imul(seed, 2654435761) | 1;
  return (below) => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 8) % below;
  };
}

describe("undo and redo step by step", () => {
  beforeAll(async () => {
    await initSheetwrite();
  });

  const sequences: [string, (DocumentOp | DocumentOp[])[]][] = [
    ["a value typed into an inserted row", [insert_rows(1, 1), type_number(1, 42)]],
    ["one step that deletes a row and types under it", [[delete_rows(1, 1), type_number(4, 555)]]],
    ["one step that moves cells and merges over them", [[move_cells(5, 5, 3), merge_rows(2, 4)]]],
    ["a merge moved onto part of itself", [merge_rows(8, 9), move_cells(7, 9, 6)]],
    ["a value typed into a row that is then deleted", [type_number(2, 42), delete_rows(2, 1)]],
    [
      "values around several row edits",
      [
        type_number(4, 40),
        insert_rows(2, 3),
        type_number(3, 41),
        delete_rows(1, 4),
        type_number(1, 42),
        insert_rows(0, 1),
      ],
    ],
  ];

  test.each(sequences)("%s comes back at every step", (_name, operations) => {
    const { controller, values, edit, close } = open_document();
    const states = [values()];
    for (const step of operations) {
      edit(...[step].flat());
      states.push(values());
    }

    for (const state of states.slice(0, -1).reverse()) {
      controller.undo();
      expect(values()).toEqual(state);
    }
    for (const state of states.slice(1)) {
      controller.redo();
      expect(values()).toEqual(state);
    }
    close();
  });

  const peer_cases: [string, DocumentOp[], DocumentOp, CellScalar[]][] = [
    [
      "a peer's row above deleted rows",
      [delete_rows(4, 2)],
      insert_rows(0, 1),
      [null, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
    ],
    [
      "a peer's row between inserted ones stays",
      [insert_rows(4, 3)],
      insert_rows(5, 1),
      [1, 2, 3, 4, null, 5, 6, 7, 8, 9, 10, 11, 12],
    ],
    [
      "rows a peer deleted on both sides of ours",
      [delete_rows(4, 2)],
      delete_rows(3, 2),
      [1, 2, 3, 5, 6, 8, 9, 10, 11, 12],
    ],
    [
      "a peer deletes some of the inserted rows and one below",
      [insert_rows(4, 3)],
      delete_rows(6, 2),
      [1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12],
    ],
    [
      "a typed value under an insert of our own, moved by a peer",
      [type_number(4, 40), insert_rows(0, 2)],
      insert_rows(6, 1),
      [1, 2, 3, 4, null, 5, 6, 7, 8, 9, 10, 11, 12],
    ],
  ];

  test.each(peer_cases)("%s", (_name, operations, peer, undone) => {
    const { controller, values, edit, peer_edits, close } = open_document();
    for (const operation of operations) edit(operation);
    peer_edits(peer);
    const together = values();

    for (const _ of operations) controller.undo();
    expect(values()).toEqual(undone);
    for (const _ of operations) controller.redo();
    expect(values()).toEqual(together);
    for (const _ of operations) controller.undo();
    expect(values()).toEqual(undone);
    close();
  });

  test("a peer's edit between undo and redo", () => {
    const { controller, values, edit, peer_edits, close } = open_document();
    edit(insert_rows(1, 1));
    edit(type_number(1, 42));
    controller.undo();
    controller.undo();
    peer_edits(insert_rows(0, 1));

    controller.redo();
    controller.redo();
    expect(values().slice(0, 4)).toEqual([null, 1, 42, 2]);
    close();
  });

  test("a step whose cells a peer deleted is skipped and does not undo the one before it", () => {
    const { controller, reported, values, edit, peer_edits, close } = open_document();
    edit(type_number(0, 40));
    edit(type_number(4, 42));
    peer_edits(delete_rows(4, 1));
    const left = [40, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12];

    controller.undo();
    expect(values()).toEqual(left);
    expect(reported).toEqual([{ direction: "undo", name: "Change", shortened: true, spared: 0 }]);
    controller.redo();
    expect(values()).toEqual(left);
    controller.undo();
    controller.undo();
    expect(values()).toEqual([1, ...left.slice(1)]);
    close();
  });

  /** The formula waits for a sheet that isn't there yet, whatever happens to one that comes later. */
  test.each<[string, DocumentOp]>([
    ["renames", { op: "renameSheet", sheet: "late", name: "Final" }],
    ["inserts a row in", { op: "addRows", sheet: "late", at: 0, count: 1 }],
  ])("a formula from before a sheet stays when a peer %s that sheet", (_name, peer) => {
    const { store, controller, edit, peer_edits, close } = open_document();
    const addr = { sheet: SHEET, row: 0, col: 0 };
    edit({ op: "set", addr, value: { kind: "formula", src: "=Late!A1" } });
    edit(type_number(0, 40));
    const columns: Sheet["columns"] = [
      { key: "value", header: "Value", width: 80, type: "number" },
    ];
    const sheet = { id: "late", name: "Late", order: 1, rowCount: 3, columns, cells: [] };
    edit({ op: "addSheet", sheet });
    peer_edits(peer);

    controller.undo();
    controller.undo();

    expect(store.getWorkbook().sheets.map(({ id }) => id)).toEqual([SHEET]);
    expect(store.getFormula(addr)).toBe("=Late!A1");
    close();
  });

  type Apply = SheetwriteStore["applyTransaction"];
  const wrappers: [string, (apply: Apply) => Apply, boolean][] = [
    [
      "copies the transaction",
      (apply) => (transaction, options) => apply(structuredClone(transaction), options),
      true,
    ],
    [
      "copies the result",
      (apply) => (transaction, options) => structuredClone(apply(transaction, options)),
      true,
    ],
    ["leaves out the options", (apply) => (transaction) => apply(transaction), false],
  ];

  test.each(wrappers)("a host's applyTransaction that %s", (_name, wrap, can_undo) => {
    const { store, controller, values, edit, close } = open_document();
    edit(type_number(1, 41));
    store.applyTransaction = wrap(store.applyTransaction.bind(store));
    edit(type_number(0, 40));
    expect(values().slice(0, 2)).toEqual([40, 41]);

    // Without the options the step has no undo, so the steps before it go too.
    expect(controller.canUndo).toBe(can_undo);
    controller.undo();
    controller.undo();
    expect(values().slice(0, 2)).toEqual(can_undo ? [1, 2] : [40, 41]);
    close();
  });

  test("random edits of the user and a peer", () => {
    for (let seed = 1; seed <= 150; seed++) {
      const random = random_numbers(seed);
      const { controller, values, edit, peer_edits, close } = open_document();
      const model = new SheetModel();
      const undone: ModelStep[] = [];
      const done: ModelStep[] = [];
      const log: string[] = [];

      for (let turn = 0; turn < 25; turn++) {
        const rows = model.visible();
        const at = random(rows.length);
        const count = 1 + random(Math.min(3, rows.length - at));
        const row = rows[at];
        if (!row || rows.length < 8) break;

        const kind = ["edit", "edit", "edit", "undo", "undo", "redo", "peer-in", "peer-out"][
          random(8)
        ];
        log.push(`${kind} ${at}+${count}`);
        if (kind === "undo" || kind === "redo") {
          const [from, to] = kind === "undo" ? [done, undone] : [undone, done];
          const step = from.pop();
          if (step) {
            controller[kind]();
            model.apply(step, kind);
            to.push(step);
          }
        } else if (kind === "peer-in") {
          peer_edits(insert_rows(at, count));
          model.insert(at, count);
        } else if (kind === "peer-out") {
          peer_edits(delete_rows(at, count));
          for (const gone of rows.slice(at, at + count)) gone.deleted_by_peer = true;
        } else {
          undone.length = 0;
          const edits = Array.from({ length: 1 + random(3) }, () =>
            model.edit((["type", "insert", "delete"] as const)[random(3)]!, random(1000), random),
          );
          edit(...edits.map(({ operation }) => operation));
          done.push(edits.map(({ change }) => change));
          log.push(JSON.stringify(edits.map(({ operation }) => operation)));
        }
        const expected = model.visible().map((visible) => visible.value);
        expect({ seed, log, values: values() }).toEqual({ seed, log, values: expected });
      }
      close();
    }
  });
});
