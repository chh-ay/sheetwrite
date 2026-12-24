import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import {
  type DocumentOp,
  initSheetwrite,
  MemoryPersistenceAdapter,
  type PersistenceAdapter,
  SheetwriteStore,
  type VersionedOperation,
  type WorkbookSnapshot,
} from "../src/index.js";
import { gridFromSnapshot } from "../src/persistence.js";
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

/**
 * Random stories that once went wrong: marks for the same cell made two edits conflict, a mark that
 * arrived late replaced a newer one, or a Delete was refused because someone's spill was there.
 */
const STORIES: [string, StoryKind, number[]][] = [
  ["two", { people: 2, late: false }, [2, 5, 47, 96, 237, 259, 294, 325, 405, 470]],
  ["three", { people: 3, late: false }, [2, 282]],
  ["two, with late messages,", { people: 2, late: true }, [7, 30]],
  ["three, with late messages,", { people: 3, late: true }, [30, 120, 845]],
];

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

function snapshot(columns = COLUMNS): WorkbookSnapshot {
  return {
    schemaVersion: 2,
    documentId: DOCUMENT,
    version: 0,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Sheet 1",
        order: 0,
        rowCount: ROWS,
        columns: Array.from({ length: columns }, (_, column) => {
          const key = `c${column}`;
          return { key, header: key, width: 80 };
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

function client(adapter: PersistenceAdapter, author: string, from = snapshot()) {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = gridFromSnapshot(host, from);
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

/** A server whose accepted versions wait in `sent` until a test passes them on. */
class MailingAdapter extends MemoryPersistenceAdapter {
  readonly sent: VersionedOperation[] = [];

  override async commit(
    request: Parameters<MemoryPersistenceAdapter["commit"]>[0],
  ): ReturnType<MemoryPersistenceAdapter["commit"]> {
    const response = await super.commit(request);
    if (response.status === "applied") {
      const { operations, clientMutationId: client_mutation_id, authorId: author_id } = request;
      this.sent.push({
        version: response.version,
        operations: structuredClone(operations) as DocumentOp[],
        clientMutationId: client_mutation_id,
        ...(author_id === undefined ? {} : { authorId: author_id }),
      });
    }

    return response;
  }
}

interface StoryKind {
  people: number;
  /** Others' versions also arrive one by one, late, and undo works on edits that aren't sent yet. */
  late: boolean;
}

const STORY_STEPS = 14;
const STORY_ROWS = 16;

/**
 * Plays random edits, undos and exchanges, where no two people write the same cell, and returns
 * what everyone, the saved workbook and each reopened copy show at the end.
 */
async function play(seed: number, { people: count, late }: StoryKind): Promise<string[]> {
  let state = seed * 7919;
  const pick = (below: number): number => {
    state = (state * 48271) % 2147483647;
    return state % below;
  };

  const columns = 2 * count;
  const adapter = new MailingAdapter(snapshot(columns));
  const people = Array.from({ length: count }, (_, at) =>
    client(adapter, `person ${at}`, snapshot(columns)),
  );
  const received = people.map(() => 0);

  const exchange_all = async (value: number): Promise<void> => {
    for (const [col, person] of people.entries()) {
      const addr = { sheet: "s1", row: 26, col };
      person.enter({ op: "set", addr, value: { kind: "literal", value } });
      await person.exchange();
    }
  };

  const receive = async (who: number, versions: number): Promise<void> => {
    for (const version of adapter.sent.slice(received[who], received[who]! + versions)) {
      await people[who]!.sync.applyVersionedOperation(version);
      received[who]! += 1;
    }
  };

  const steps = ["enter", "enter", "enter", "enter", "enter", "clear", "clear"];
  steps.push("enter", "enter", "undo", "redo", "sync", ...(late ? ["receive", "receive"] : []));
  for (let step = 0; step < STORY_STEPS; step += 1) {
    const who = pick(count);
    const person = people[who]!;
    const [row, col] = [pick(8), pick(2) * count + who];
    const action = steps[pick(steps.length)];

    if (action === "enter") {
      const down = pick(2) === 1;
      const src = down ? `=SEQUENCE(${1 + pick(4)})` : `=SEQUENCE(1,${1 + pick(3)})`;
      person.grid.applyTransaction({ patches: [formula(row, col, src)] });
    } else if (action === "clear") {
      person.grid.applyTransaction({ patches: [clear(row, col)] });
    } else if (action === "sync") {
      await person.exchange();
    } else if (action === "receive") {
      await receive(who, 1 + pick(3));
    } else {
      if (action === "undo") person.grid.undo();
      else person.grid.redo();

      if (!late) {
        await exchange_all(step);
        await exchange_all(step);
      }
    }
  }

  // No new edit at the end: it would correct marks that differ, and so hide them.
  for (const person of people) await person.exchange();
  for (const who of people.keys()) await receive(who, adapter.sent.length);

  const view = (
    snapshot_shown: WorkbookSnapshot,
    store: Pick<SheetwriteStore, "getCell"> = opened(snapshot_shown),
  ): string => {
    const cells = Array.from({ length: STORY_ROWS * columns }, (_, at) => {
      const addr = { sheet: "s1", row: Math.floor(at / columns), col: at % columns };
      return store.getCell(addr).resolved ?? null;
    });
    const holders = (snapshot_shown.sheets[0]?.spillHolders ?? []).map(
      (holder) => `${holder.row},${holder.col}`,
    );
    return JSON.stringify([cells, holders.toSorted()]);
  };

  return [
    ...people.map(({ grid }) => view(grid.exportSnapshot(), grid.store)),
    view(await adapter.load(DOCUMENT)),
    ...people.map(({ grid }) => view(grid.exportSnapshot())),
  ];
}

describe("people who never write the same cell", () => {
  for (const [name, kind, seeds] of STORIES) {
    it(`${name} see the same, and nobody has to reload`, async () => {
      for (const seed of seeds) {
        const [first, ...others] = await play(seed, kind);
        expect({ seed, others }).toEqual({ seed, others: others.map(() => first!) });
      }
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
    store.loadPage("s1", { start: 0, columns: [{ start: 0, end: COLUMNS, keys }], rows });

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

  it("an edit reports the mark it brings, not an operation it left out", () => {
    const { store, controller, commit } = controlled();
    commit(ACROSS);
    const other = opened(store.exportSnapshot());

    // A merge of one cell isn't one, so it's left out, and the engine adds the mark.
    const left_out: DocumentOp = {
      op: "addMerge",
      sheet: "s1",
      merge: { r0: 20, c0: 0, r1: 20, c1: 0 },
    };
    const outcome = controller.commit([DOWN, left_out], "api");
    expect(shown(store)).toEqual(ACROSS_HOLDS);

    if (outcome.status !== "applied") throw new Error(outcome.status);
    const { patches } = outcome.transaction;
    expect(patches.map(({ op }) => op)).toEqual(["set", "setSpillHolders"]);

    other.applyTransaction({ patches }, { source: "remote" });
    expect(shown(other)).toEqual(ACROSS_HOLDS);
    expect(other.exportSnapshot().sheets).toEqual(store.exportSnapshot().sheets);
  });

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
