import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import {
  createGridFromSnapshot,
  type DocumentOp,
  initSheetwrite,
  MemoryPersistenceAdapter,
  SheetwriteStore,
  type WorkbookSnapshot,
} from "../src/index.js";
import { SyncCoordinator } from "../src/sync-entry.js";
import { installCanvasTestStubs } from "../src/testing.js";

const DOCUMENT = "shared";
const ROWS = 32;
const COLUMNS = 4;

/** Two spills that both want B8, from the cells A8 and B6. */
const ACROSS = formula(7, 0, "=SEQUENCE(1,3)");
const DOWN = formula(5, 1, "=SEQUENCE(3)");
const ACROSS_HOLDS = ["#SPILL!", null, 2, 1, 3];
const DOWN_HOLDS = [1, 2, 3, "#SPILL!", null];

const releases: (() => void)[] = [];

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  releases.push(installCanvasTestStubs());
});

afterEach(() => {
  for (const release of releases.splice(0).reverse()) release();
});

function formula(row: number, col: number, src: string): DocumentOp {
  return { op: "set", addr: { sheet: "s1", row, col }, value: { kind: "formula", src } };
}

function clear(row: number, col: number): DocumentOp {
  const at = { row, col };
  return { op: "clearRange", range: { sheet: "s1", start: at, end: at }, contents: true };
}

function snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    documentId: DOCUMENT,
    version: 0,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Sheet 1",
        order: 0,
        rowCount: ROWS,
        columns: Array.from({ length: COLUMNS }, (_, column) => {
          const key = `c${column}`;
          return { key, header: key, width: 80, type: "general" as const };
        }),
        cells: [],
      },
    ],
  };
}

/** What B6, B7, B8, A8 and C8 show. */
function shown(store: Pick<SheetwriteStore, "getCell">): unknown[] {
  const cells = [
    [5, 1],
    [6, 1],
    [7, 1],
    [7, 0],
    [7, 2],
  ] as const;

  return cells.map(([row, col]) => store.getCell({ sheet: "s1", row, col }).resolved ?? null);
}

function client(adapter: MemoryPersistenceAdapter, author: string, from = snapshot()) {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, from);
  const sync = new SyncCoordinator(grid, adapter, {
    documentId: DOCUMENT,
    serverVersion: from.version ?? 0,
    authorId: author,
  });
  releases.push(() => {
    sync.destroy();
    grid.destroy();
    host.remove();
  });

  return {
    grid,
    sync,
    enter: (patch: DocumentOp) => {
      expect(grid.applyTransaction({ patches: [patch] }).status).toBe("applied");
    },
    /** Sends what is new here, and brings what the others sent before. */
    exchange: async () => {
      await sync.flush();
      const recovery = await sync.recoverConflict();
      if (recovery.status === "no-conflict") return;

      expect(recovery.status).toBe("recovered");
      await sync.flush();
    },
    shown: () => shown(grid.store),
  };
}

function opened(saved: WorkbookSnapshot): SheetwriteStore {
  const store = SheetwriteStore.fromSnapshot(saved);
  releases.push(() => store.dispose());
  return store;
}

describe("two people and overlapping spills", () => {
  for (const [name, first, second, expected] of [
    ["A8 first", ACROSS, DOWN, ACROSS_HOLDS],
    ["B6 first", DOWN, ACROSS, DOWN_HOLDS],
  ] as const) {
    it(`one enters both, ${name}: the other and the saved workbook show the same`, async () => {
      const adapter = new MemoryPersistenceAdapter(snapshot());
      const [alice, bob] = [client(adapter, "alice"), client(adapter, "bob")];
      alice.enter(first);
      alice.enter(second);
      expect(alice.shown()).toEqual(expected);

      await alice.exchange();
      bob.enter(formula(20, 3, "=1"));
      await bob.exchange();
      expect(bob.shown()).toEqual(expected);

      const saved = await adapter.load(DOCUMENT);
      expect(shown(opened(saved))).toEqual(expected);
      expect(shown(opened(alice.grid.exportSnapshot()))).toEqual(expected);
    });
  }

  for (const order of [
    ["alice", "bob"],
    ["bob", "alice"],
  ] as const) {
    it(`both enter one at the same time, ${order[0]}'s arrives first`, async () => {
      const adapter = new MemoryPersistenceAdapter(snapshot());
      const people = { alice: client(adapter, "alice"), bob: client(adapter, "bob") };
      people.alice.enter(ACROSS);
      people.bob.enter(DOWN);

      const [early, late] = order;
      await people[early].exchange();
      await people[late].exchange();
      people[early].enter(formula(20, 3, "=1"));
      await people[early].exchange();

      const saved = await adapter.load(DOCUMENT);
      const views = [people.alice.shown(), people.bob.shown(), shown(opened(saved))];
      expect(views).toEqual([DOWN_HOLDS, DOWN_HOLDS, DOWN_HOLDS]);
    });
  }
});

describe("a client that has loaded only half of the rows", () => {
  function half_loaded(): SheetwriteStore {
    const { sheets, workbook } = snapshot();
    const sheet = sheets[0]!;
    const { columns } = sheet;
    const store = new SheetwriteStore(
      {
        activeSheet: workbook.activeSheet,
        sheets: [{ id: sheet.id, name: sheet.name, rowCount: sheet.rowCount, columns }],
      },
      undefined,
      { storage: "paged" },
    );
    releases.push(() => store.dispose());
    const keys = columns.map(({ key }) => key);
    const blank = Object.fromEntries(keys.map((key) => [key, null]));
    const rows = Array.from({ length: ROWS / 2 }, () => blank);
    store.loadPage("s1", 0, [{ start: 0, end: COLUMNS, keys }], rows);

    return store;
  }

  /** Enters both spills in `editor` and gives `reader` each edit as the server sends it. */
  function edit_and_follow(editor: SheetwriteStore, reader: SheetwriteStore): void {
    const sent: DocumentOp[][] = [];
    editor.on("change", ({ transaction }) => sent.push([...transaction.patches]));
    for (const patch of [ACROSS, DOWN]) {
      expect(editor.applyTransaction({ patches: [patch] }).status).toBe("applied");
    }
    for (const patches of sent) reader.applyTransaction({ patches }, { source: "remote" });
  }

  it("sees the holder that the editor sees", () => {
    const [editor, reader] = [opened(snapshot()), half_loaded()];
    edit_and_follow(editor, reader);
    expect([shown(editor), shown(reader)]).toEqual([ACROSS_HOLDS, ACROSS_HOLDS]);
  });

  it("shows the same as the others when it is the editor", () => {
    const [editor, reader] = [half_loaded(), opened(snapshot())];
    edit_and_follow(editor, reader);
    expect([shown(editor), shown(reader)]).toEqual([DOWN_HOLDS, DOWN_HOLDS]);
  });
});

describe("undo and redo", () => {
  function controlled() {
    const store = opened(snapshot());
    const controller = new DocumentController({
      store,
      readOnly: () => false,
      epoch: () => 0,
      materializeVirtualColumns: (patches) => patches,
      onMutationRejected: (issues) => {
        throw new Error(`Rejected: ${JSON.stringify(issues)}`);
      },
      onHistoryApplied: () => {},
    });
    releases.push(() => controller.destroy());
    const commit = (patch: DocumentOp) => {
      expect(controller.commit([patch], "api").status).toBe("applied");
    };
    return { store, controller, commit };
  }

  for (const [name, edit] of [
    ["clearing the holder", clear(7, 0)],
    ["replacing the holder", formula(7, 0, "=1+1")],
    ["deleting the holder's row", { op: "removeRows", sheet: "s1", at: 7, count: 1 }],
    ["inserting a row above", { op: "addRows", sheet: "s1", at: 0, count: 1 }],
  ] as [string, DocumentOp][]) {
    it(`bring the holder back after ${name}`, () => {
      const { store, controller, commit } = controlled();
      commit(ACROSS);
      commit(DOWN);
      const before = store.exportSnapshot();
      expect(before.sheets[0]?.spillHolders).toEqual([{ row: 7, col: 0 }]);
      expect(shown(store)).toEqual(ACROSS_HOLDS);

      commit(edit);
      const after = store.exportSnapshot();
      const after_shown = shown(store);

      controller.undo();
      expect(store.exportSnapshot()).toEqual(before);
      expect(shown(store)).toEqual(ACROSS_HOLDS);

      controller.redo();
      expect(store.exportSnapshot()).toEqual(after);
      expect(shown(store)).toEqual(after_shown);
    });
  }

  it("undoing the holder's entry lets the other one take the cells", () => {
    const { store, controller, commit } = controlled();
    commit(ACROSS);
    commit(DOWN);
    controller.undo();
    expect(shown(store)).toEqual([null, null, 2, 1, 3]);
    expect(store.exportSnapshot().sheets[0]?.spillHolders).toBeUndefined();

    controller.redo();
    expect(shown(store)).toEqual(ACROSS_HOLDS);
  });
});
