import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  createGrid,
  type DataSource,
  type DataSourcePage,
  type DocumentOp,
  initSheetwrite,
  SheetwriteStore,
} from "../src/index.js";
import { encodeRowOrder, ROW_ORDER_ENCODING } from "../src/row-order.js";
import { SyncCoordinator } from "../src/sync.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type {
  PersistenceAdapter,
  PersistenceCommitResponse,
  Range,
  Workbook,
} from "../src/types.js";

const ROWS = 12;
const KEYS = ["a", "b"];

const cleanups: Array<() => void> = [];
const pending = new Map<number, FrameRequestCallback>();

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  cleanups.push(installCanvasTestStubs());
  const { requestAnimationFrame: request, cancelAnimationFrame: cancel } = globalThis;
  let next = 0;
  globalThis.requestAnimationFrame = (callback) => {
    pending.set(++next, callback);
    return next;
  };
  globalThis.cancelAnimationFrame = (id) => pending.delete(id);

  cleanups.push(() => {
    pending.clear();
    globalThis.requestAnimationFrame = request;
    globalThis.cancelAnimationFrame = cancel;
  });
});

afterEach(() => {
  for (const cleanup of cleanups.splice(0).reverse()) cleanup();
  document.body.replaceChildren();
});

async function settle(): Promise<void> {
  for (let turn = 0; turn < 40; turn += 1) await Promise.resolve();
  while (pending.size > 0) {
    const callbacks = [...pending.values()];
    pending.clear();
    for (const callback of callbacks) callback(performance.now());
  }
}

function workbook(): Workbook {
  const columns = KEYS.map((key) => ({ key, header: key, width: 80, type: "general" as const }));
  return { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: ROWS, columns }] };
}

function range(r0: number, c0: number, r1: number, c1: number): Range {
  return { sheet: "s", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } };
}

function shown_values(store: SheetwriteStore): unknown[][] {
  const row_count = store.getWorkbook().sheets[0]!.rowCount;
  return Array.from({ length: row_count }, (_, row) =>
    KEYS.map((_key, col) => store.getCell({ sheet: "s", row, col }).resolved),
  );
}

/**
 * A grid that syncs with a server. Each step between them happens when the test says so: a page
 * is read, it arrives, a commit reaches the server, its confirmation arrives.
 */
function open_synced_grid(mode: "paged" | "dense") {
  const server = new SheetwriteStore(workbook());
  const first_rows = Array.from({ length: ROWS }, (_, row) => ({ a: row, b: 100 + row }));
  server.loadPage("s", 0, [{ start: 0, end: KEYS.length, keys: KEYS }], first_rows);

  const unread: Array<() => void> = [];
  const read: Array<() => void> = [];
  const datasource: DataSource = {
    capabilities: { columns: "windowed" },
    getRows: ({ start, end, columns }) => {
      const { promise, resolve } = Promise.withResolvers<DataSourcePage>();
      unread.push(() => {
        const asked = new Set(columns.flatMap(({ keys }) => keys));
        const rows = shown_values(server)
          .slice(start, end)
          .map((cells) =>
            Object.fromEntries(
              KEYS.map((key, col) => [key, cells[col]] as const).filter(([key]) => asked.has(key)),
            ),
          ) as DataSourcePage["rows"];
        read.push(() => resolve({ start, columns, rows }));
      });
      return promise;
    },
  };

  let version = 1;
  const commits: Array<() => void> = [];
  const confirmations: Array<() => void> = [];
  const lost_answers: Array<() => void> = [];
  const known = new Map<string, number>();
  const adapter: PersistenceAdapter = {
    load: () => Promise.reject(new Error("not used")),
    commit: ({ operations, clientMutationId: client_mutation_id }) => {
      const { promise, resolve, reject } = Promise.withResolvers<PersistenceCommitResponse>();
      commits.push(() => {
        const known_version = known.get(client_mutation_id);
        if (known_version === undefined) {
          expect(server.applyTransaction({ patches: operations.slice() }).status).toBe("applied");
          version += 1;
          known.set(client_mutation_id, version);
        }
        const response: PersistenceCommitResponse = {
          status: known_version === undefined ? "applied" : "duplicate",
          version: known_version ?? version,
          clientMutationId: client_mutation_id,
        };
        confirmations.push(() => resolve(response));
        lost_answers.push(() => reject(new Error("the answer is lost")));
      });
      return promise;
    },
  };

  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 600 }, clientHeight: { value: 900 } });
  document.body.appendChild(host);
  const grid = createGrid(host, {
    workbook: workbook(),
    datasource,
    datasourceStorage: { mode, chunkRows: 16 },
  });
  const { store } = grid;
  if (!(store instanceof SheetwriteStore)) throw new Error("the grid made another store");
  let mutation = 0;
  const sync = new SyncCoordinator(grid, adapter, {
    documentId: "d",
    serverVersion: version,
    createMutationId: () => `m${++mutation}`,
  });
  cleanups.push(() => {
    sync.destroy();
    grid.destroy();
    server.dispose();
  });

  const run = async (steps: Array<() => void>) => {
    for (const step of steps.splice(0)) step();
    await settle();
  };
  const read_pages = () => run(unread);
  const answer = () => run(read);
  return {
    server,
    store,
    read_pages,
    answer,
    edit: (operation: DocumentOp) =>
      expect(grid.applyTransaction({ patches: [operation] }).status).toBe("applied"),
    /** The server gets the commits; the grid hears nothing yet. */
    send: async () => {
      void sync.flush().catch(() => {});
      await settle();
      await run(commits);
    },
    confirm: () => run(confirmations),
    lose_the_answer: () => {
      confirmations.length = 0;
      return run(lost_answers);
    },
    save: async () => {
      void sync.flush();
      await settle();
      await run(commits);
      await run(confirmations);
    },
    /** Someone else's edit reaches the server; the grid hears of it when the result is called. */
    others: (operation: DocumentOp) => {
      expect(server.applyTransaction({ patches: [operation] }).status).toBe("applied");
      version += 1;
      const heard = { version, operations: [operation] };
      return () => sync.applyVersionedOperation(heard);
    },
    /** Answers until the grid asks for nothing more, and returns how many requests that took. */
    answer_until_quiet: async () => {
      let request_count = 0;
      for (let round = 0; round < 10; round += 1) {
        await settle();
        if (unread.length === 0 && read.length === 0) return request_count;
        request_count += unread.length;
        await read_pages();
        await answer();
      }
      throw new Error("the grid never stops asking for its rows");
    },
  };
}

const moves: Array<[name: string, operation: DocumentOp]> = [
  ["inserts rows", { op: "addRows", sheet: "s", at: 3, count: 2 }],
  ["removes rows", { op: "removeRows", sheet: "s", at: 3, count: 2 }],
  ["moves rows", { op: "moveRows", sheet: "s", from: 2, count: 1, to: 7 }],
  ["cuts cells", { op: "moveCells", range: range(2, 0, 2, 1), to: { sheet: "s", row: 8, col: 0 } }],
  [
    "sorts rows",
    {
      op: "permuteRows",
      range: range(2, 0, 4, 1),
      encoding: ROW_ORDER_ENCODING,
      order: encodeRowOrder(Uint32Array.from([1, 2, 0])),
    },
  ],
];

describe.each(["paged", "dense"] as const)("a synced %s sheet with a data source", (mode) => {
  it.each(moves)(
    "ends like the server when a page arrives before the grid hears that someone %s",
    async (_name, operation) => {
      const { server, store, read_pages, answer, answer_until_quiet, others } =
        open_synced_grid(mode);
      await settle();
      const hear = others(operation);
      await read_pages();
      await answer();
      await hear();

      // Two for the two places of a cut, or for the rows that a page read after a removal lacks.
      expect(await answer_until_quiet()).toBeLessThanOrEqual(2);
      expect(shown_values(store)).toEqual(shown_values(server));
    },
  );

  it.each([
    [
      "a value",
      {
        op: "set",
        addr: { sheet: "s", row: 5, col: 0 },
        value: { kind: "literal", value: "mine" },
      },
    ],
    ["a format", { op: "setRangeStyle", range: range(5, 0, 5, 0), style: { bold: true } }],
  ] as Array<[string, DocumentOp]>)(
    "keeps %s of the user when a page was read before the server had it",
    async (_name, operation) => {
      const { server, store, read_pages, answer, answer_until_quiet, edit, save, others } =
        open_synced_grid(mode);
      await answer_until_quiet();
      // Someone else's cut makes the grid ask again, and the edit comes before that request.
      await others(moves[3]![1])();
      edit(operation);
      const mine = () => {
        const { resolved, style } = store.getCell({ sheet: "s", row: 5, col: 0 });
        return [resolved, style?.bold === true];
      };
      const right = mine();
      await settle();
      await read_pages();
      await save();
      await answer();

      expect(mine()).toEqual(right);
      await answer_until_quiet();
      expect(shown_values(store)).toEqual(shown_values(server));
    },
  );

  it("asks for moved cells under an own edit once it is saved, and not again and again before", async () => {
    const { server, store, read_pages, answer, answer_until_quiet, edit, save, others } =
      open_synced_grid(mode);
    const sort = moves[4]![1];
    await settle();
    const hear = others(sort);
    await read_pages();
    await answer();
    await hear();
    // The page had their sort already, so these rows are wrong when the user sorts them, too.
    edit(sort);

    expect(await answer_until_quiet()).toBeLessThanOrEqual(2);
    await save();
    expect(await answer_until_quiet()).toBeLessThanOrEqual(2);
    expect(shown_values(store)).toEqual(shown_values(server));
  });

  it("loads the rows around new ones that the user inserted before any row came", async () => {
    const { server, store, answer_until_quiet, edit, save } = open_synced_grid(mode);
    edit(moves[0]![1]);
    await answer_until_quiet();
    const shown = shown_values(store);
    await save();
    await answer_until_quiet();
    expect(shown).toEqual(shown_values(server));
    expect(shown_values(store)).toEqual(shown);
  });

  it("asks again after the send for the rows that were on their way", async () => {
    const { server, store, answer_until_quiet, edit, save } = open_synced_grid(mode);
    edit(moves[0]![1]);
    await settle();
    await save();
    await answer_until_quiet();
    expect(shown_values(store)).toEqual(shown_values(server));
  });

  describe.each(moves.slice(0, 3))("when the user %s", (_name, operation) => {
    /** The rows as the user should see them from now on. */
    async function open_and_edit() {
      const synced = open_synced_grid(mode);
      await synced.answer_until_quiet();
      synced.edit(operation);
      const expected = new SheetwriteStore(workbook());
      const rows = Array.from({ length: ROWS }, (_, row) => ({ a: row, b: 100 + row }));
      expected.loadPage("s", 0, [{ start: 0, end: KEYS.length, keys: KEYS }], rows);
      expected.applyTransaction({ patches: [operation] });
      cleanups.push(() => expected.dispose());
      return { ...synced, right: shown_values(expected) };
    }

    it("shows the right rows from answers without that change", async () => {
      const { server, store, answer_until_quiet, save, right } = await open_and_edit();
      await answer_until_quiet();
      expect(shown_values(store)).toEqual(right);

      await save();
      await answer_until_quiet();
      expect(shown_values(store)).toEqual(right);
      expect(shown_values(server)).toEqual(right);
    });

    it("takes no rows while the change is sent", async () => {
      const { store, read_pages, answer, answer_until_quiet, send, confirm, right } =
        await open_and_edit();
      await settle();
      await send();
      // These requests began before the change was sent, and the server reads them after it.
      await read_pages();
      await answer();
      await confirm();
      await answer_until_quiet();
      expect(shown_values(store)).toEqual(right);
    });

    it("ends right when the server got the change but its answer was lost", async () => {
      const { store, answer_until_quiet, send, lose_the_answer, save, right } =
        await open_and_edit();
      await send();
      await lose_the_answer();
      await answer_until_quiet();
      await save();
      await answer_until_quiet();
      expect(shown_values(store)).toEqual(right);
    });
  });
});
