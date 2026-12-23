import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  type DocumentOp,
  type Grid,
  initSheetwrite,
  MemoryPersistenceAdapter,
  SheetwriteStore,
  type WorkbookSnapshot,
} from "../src/index.js";
import { SyncCoordinator } from "../src/sync-entry.js";
import { installCanvasTestStubs } from "../src/testing.js";

const DOCUMENT = "shared";
const ROWS = 6;
const COLUMNS = 3;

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

function enter(row: number, col: number, src: string): DocumentOp {
  return { op: "set", addr: { sheet: "s1", row, col }, value: { kind: "formula", src } };
}

function type(row: number, col: number, value: number): DocumentOp {
  return { op: "set", addr: { sheet: "s1", row, col }, value: { kind: "literal", value } };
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

function open_grid(from = snapshot()): Grid {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, from);
  releases.push(() => {
    grid.destroy();
    host.remove();
  });
  return grid;
}

function size(grid: Grid): [rows: number, columns: number] {
  const sheet = grid.store.getWorkbook().sheets[0]!;
  return [sheet.rowCount, sheet.columns.length];
}

function shown(grid: Pick<Grid, "store">, row: number, col: number): unknown {
  return grid.store.getCell({ sheet: "s1", row, col }).resolved ?? null;
}

function commit(grid: Grid, ...patches: DocumentOp[]): void {
  expect(grid.applyTransaction({ patches }).status).toBe("applied");
}

interface Person {
  readonly grid: Grid;
  readonly sync: SyncCoordinator;
}

function two_people(adapter: MemoryPersistenceAdapter): [alice: Person, bob: Person] {
  const person = (author_id: string): Person => {
    const grid = open_grid();
    const options = { documentId: DOCUMENT, serverVersion: 0, authorId: author_id };
    const sync = new SyncCoordinator(grid, adapter, options);
    releases.push(() => sync.destroy());
    return { grid, sync };
  };

  return [person("alice"), person("bob")];
}

/** Sends what each of `people` has, one after the other, and brings them what the others sent. */
async function exchange(...people: Person[]): Promise<void> {
  for (const { sync } of people) {
    await sync.flush();
    const { status } = await sync.recoverConflict();
    expect(["no-conflict", "recovered"]).toContain(status);
    await sync.flush();
  }
}

describe("a sheet grows for a spill", () => {
  it("to the rows and columns it needs, in one undo step", () => {
    const grid = open_grid();
    commit(grid, enter(1, 1, "=SEQUENCE(9,4)"));
    expect(size(grid)).toEqual([10, 5]);
    expect(shown(grid, 9, 4)).toBe(36);

    grid.undo();
    expect([size(grid), shown(grid, 1, 1)]).toEqual([[ROWS, COLUMNS], null]);
    grid.redo();
    expect([size(grid), shown(grid, 9, 4)]).toEqual([[10, 5], 36]);
  });

  it("also for one that gets longer, and for one that feeds on it", () => {
    const grid = open_grid();
    commit(grid, type(0, 0, 2));
    commit(grid, enter(0, 1, "=SEQUENCE(A1)"));
    commit(grid, enter(0, 2, "=TRANSPOSE(B1#)"));
    expect(size(grid)).toEqual([ROWS, 4]);

    commit(grid, type(0, 0, 8));
    expect(size(grid)).toEqual([8, 10]);
    expect([shown(grid, 7, 1), shown(grid, 0, 9)]).toEqual([8, 8]);
  });

  it("but not when something is in its way, or past Excel's last row", () => {
    const grid = open_grid();
    commit(grid, type(4, 0, 1), enter(0, 0, "=SEQUENCE(9)"));
    commit(grid, enter(1, 2, "=SEQUENCE(1048576)"));
    expect([shown(grid, 0, 0), shown(grid, 1, 2)]).toEqual(["#SPILL!", "#SPILL!"]);
    expect(size(grid)).toEqual([ROWS, COLUMNS]);
  });

  it("once for a range that is written past the last row", () => {
    const grid = open_grid();
    commit(grid, type(0, 0, 5), type(1, 0, 7));
    commit(grid, enter(1, 1, "=A1:A15*1"));
    expect(size(grid)).toEqual([16, COLUMNS]);
    expect([1, 2, 15].map((row) => shown(grid, row, 1))).toEqual([5, 7, 0]);

    grid.undo();
    expect([size(grid), shown(grid, 1, 1)]).toEqual([[ROWS, COLUMNS], null]);
  });

  it.each([
    ["=A:A*2", 1, ROWS],
    ["=SORT(A:A)", 1, ROWS],
    ["=VSTACK(A:A,1)", 0, ROWS],
    ["=1:1*2", 2, ROWS],
    // Its empty rows are part of the result, which only the sheet with more rows shows.
    ['=FILTER(A:A,A:A="")', 4, 9],
  ])(
    "not again with each edit for %s, which follows the length of the sheet",
    (source, row, rows) => {
      const grid = open_grid();
      commit(grid, type(0, 0, 5), type(1, 0, 7));
      commit(grid, enter(row, 1, source));
      for (const value of [1, 2, 3]) {
        commit(grid, type(0, 2, value));
        expect([size(grid), shown(grid, row, 1)]).toEqual([[rows, COLUMNS], "#SPILL!"]);
      }
    },
  );

  it("leaves the values of circular formulas as they were", () => {
    const grid = open_grid();
    commit(grid, {
      op: "setCalculation",
      calculation: { iterate: true, maxIterations: 1, maxChange: 0 },
    });
    commit(grid, enter(0, 0, "=A1+1"));
    const before = shown(grid, 0, 0);
    commit(grid, enter(0, 1, "=SEQUENCE(9)"));
    expect([before, shown(grid, 0, 0)]).toEqual([1, 1]);
  });
});

describe("undo beside someone else", () => {
  it("keeps the rows that hold someone else's value", () => {
    const grid = open_grid();
    commit(grid, enter(0, 0, "=SEQUENCE(9)"));
    grid.applyRemoteOperations([type(7, 1, 5)]);
    grid.undo();
    expect([size(grid)[0], shown(grid, 0, 0), shown(grid, 7, 1)]).toEqual([9, null, 5]);
  });

  it("keeps the rows that someone else's spill needs", () => {
    const grid = open_grid();
    commit(grid, enter(0, 0, "=SEQUENCE(9)"));
    grid.applyRemoteOperations([enter(0, 1, "=SEQUENCE(8)")]);
    grid.undo();
    expect([size(grid)[0], shown(grid, 0, 0), shown(grid, 7, 1)]).toEqual([8, null, 8]);
  });

  it("takes a column away that the unsent edit of someone else needs: both keep it", async () => {
    const adapter = new MemoryPersistenceAdapter(snapshot());
    const [alice, bob] = two_people(adapter);
    commit(alice.grid, enter(0, 2, "=SEQUENCE(1,2)"));
    await exchange(alice);
    commit(bob.grid, type(5, 0, 1));
    await exchange(bob);
    expect(size(bob.grid)[1]).toBe(4);

    commit(bob.grid, enter(1, 2, "=SEQUENCE(1,3)"));
    alice.grid.undo();
    await exchange(alice, bob);
    commit(alice.grid, type(5, 1, 1));
    await exchange(alice);

    const saved = SheetwriteStore.fromSnapshot(await adapter.load(DOCUMENT));
    releases.push(() => saved.dispose());
    const columns = bob.grid.store.getWorkbook().sheets[0]!.columns;
    for (const { store } of [alice.grid, bob.grid, { store: saved }]) {
      expect(store.getWorkbook().sheets[0]!.columns).toEqual(columns);
      expect([shown({ store }, 0, 2), shown({ store }, 1, 4)]).toEqual([null, 3]);
    }
    expect(columns).toHaveLength(5);
  });
});

describe("two people who paste below the last row at the same time", () => {
  async function paste_both(bob_column: number) {
    const adapter = new MemoryPersistenceAdapter(snapshot());
    const [alice, bob] = two_people(adapter);
    const room = { op: "addRows", sheet: "s1", at: ROWS, atEnd: true, automatic: true } as const;
    commit(alice.grid, { ...room, count: 2 }, type(ROWS, 0, 1), type(ROWS + 1, 0, 2));
    commit(bob.grid, { ...room, count: 3 }, type(ROWS, bob_column, 3), type(ROWS + 2, 0, 4));
    await alice.sync.flush();
    await bob.sync.flush();
    return { adapter, alice, bob, recovery: await bob.sync.recoverConflict() };
  }

  it("into other cells: both keep their values", async () => {
    const { adapter, bob, recovery } = await paste_both(1);
    expect(recovery.status).toBe("recovered");
    await bob.sync.flush();
    const store = SheetwriteStore.fromSnapshot(await adapter.load(DOCUMENT));
    releases.push(() => store.dispose());
    for (const reader of [bob.grid, { store }]) {
      const values = [shown(reader, 6, 0), shown(reader, 7, 0), shown(reader, 6, 1)];
      expect([...values, shown(reader, 8, 0)]).toEqual([1, 2, 3, 4]);
      expect(size(reader as Grid)[0]).toBe(9);
    }
  });

  it("into the same cell: it is a conflict, and nothing is overwritten", async () => {
    const { bob, recovery } = await paste_both(0);
    expect(recovery).toMatchObject({ status: "reload-required", reason: "overlapping-work" });
    expect(shown(bob.grid, ROWS, 0)).toBe(3);
    expect(bob.sync.pendingCommits()).toHaveLength(1);
  });
});

describe("two people whose spills need more rows", () => {
  it("get the larger size, keep what they haven't sent, and nobody has to reload", async () => {
    for (const [first, second] of [
      [9, 12],
      [12, 9],
      [9, 9],
    ] as const) {
      const adapter = new MemoryPersistenceAdapter(snapshot());
      const [alice, bob] = two_people(adapter);
      commit(alice.grid, enter(0, 0, `=SEQUENCE(${first})`));
      commit(bob.grid, enter(0, 1, `=SEQUENCE(${second})`));
      commit(bob.grid, type(8, 2, 7));

      await exchange(alice, bob, alice, bob);
      commit(alice.grid, type(5, 2, 1));
      await exchange(alice);

      const saved = SheetwriteStore.fromSnapshot(await adapter.load(DOCUMENT));
      releases.push(() => saved.dispose());
      for (const reader of [alice.grid, bob.grid, { store: saved }]) {
        expect(size(reader as Grid)[0]).toBe(Math.max(first, second));
        expect([shown(reader, first - 1, 0), shown(reader, second - 1, 1)]).toEqual([
          first,
          second,
        ]);
        expect(shown(reader, 8, 2)).toBe(7);
      }
    }
  });
});
