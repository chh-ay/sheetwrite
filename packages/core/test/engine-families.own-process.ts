// Engine families that load on demand, as in a browser. Node loads every family
// with the engine unless `SHEETWRITE_ENGINE_FAMILIES` says otherwise before the
// engine package loads, so `own-process.test.ts` runs this file in a process of
// its own with `SHEETWRITE_ENGINE_FAMILIES=lazy`. The tests share that
// process's families, so each one uses families no earlier test loaded.
import { describe, expect, it } from "bun:test";

import { families } from "@sheetwrite/wasm";

import { isEngineFamilyLoaded } from "../src/engine.js";
import {
  type ChangeEvent,
  type DocumentOp,
  initSheetwrite,
  loadEngineFamilies,
  type PivotDefinition,
  type SheetwriteAddon,
  SheetwriteStore,
  type Workbook,
} from "../src/index.js";
import { SearchController } from "../src/search-controller.js";
import { makeWorkbook } from "./fixtures.js";

if (process.env.SHEETWRITE_ENGINE_FAMILIES !== "lazy") {
  throw new Error("Run this file with SHEETWRITE_ENGINE_FAMILIES=lazy; see own-process.test.ts");
}

const LOADING = "#GETTING_DATA";

/** The next change event of `store` that a commit did not send: a family arrived. */
function family_arrival(store: SheetwriteStore): Promise<ChangeEvent> {
  const { promise, resolve } = Promise.withResolvers<ChangeEvent>();
  const unsubscribe = store.on("change", (event) => {
    if (event.transaction.patches.length > 0) return;
    unsubscribe();
    resolve(event);
  });
  return promise;
}

/** Loads `family` before returning, so that it arrives before any other. */
function load_now(family: string): void {
  const loader = families as unknown as { preloadSync(names: readonly string[]): void };
  loader.preloadSync([family]);
}

/** The search of a grid over `store`; `found` gets the match count of each answer. */
function search_controller(store: SheetwriteStore, found: number[]): SearchController {
  const noop = () => {};
  return new SearchController({
    store,
    loadable: store,
    activeSheet: () => "s1",
    activateSheet: noop,
    sheet: () => store.getWorkbook().sheets[0]!,
    toViewRow: (row) => row,
    viewportAnchor: () => ({ row: 0, col: 0 }),
    scrollToCell: noop,
    selectCell: noop,
    setActiveCell: noop,
    selectionScope: () => null,
    scheduleRender: noop,
    emit: (result) => found.push(result.matches.length),
    readOnly: () => true,
    commit: noop,
    schedulePrefill: () => noop,
  });
}

describe("engine families", () => {
  it("preloads the families initSheetwrite names, and only those", async () => {
    expect(isEngineFamilyLoaded("finance")).toBe(false);

    await initSheetwrite({ preload: ["finance"] });

    expect(isEngineFamilyLoaded("finance")).toBe(true);
    expect(isEngineFamilyLoaded("stats")).toBe(false);
  });

  it("opens and edits a workbook with a table before the objects family is there", () => {
    const workbook = makeWorkbook(5);
    const [sheet] = workbook.sheets;
    const at = (row: number, col: number) => ({ sheet: "s1", row, col });
    const table = {
      id: "t",
      name: "Sales",
      range: { sheet: "s1", start: at(0, 0), end: at(2, 0) },
      headerRow: true,
      totalsRow: false,
      columns: [{ id: "name", name: "Name" }],
    };
    const store = new SheetwriteStore({ ...workbook, sheets: [{ ...sheet!, tables: [table] }] });

    store.applyTransaction({
      patches: [
        { op: "set", addr: at(1, 0), value: { kind: "literal", value: 2 } },
        { op: "set", addr: at(0, 2), value: { kind: "formula", src: "=SUM(Sales[Name])" } },
        { op: "addRows", sheet: "s1", at: 2, count: 1 },
      ],
    });

    expect(isEngineFamilyLoaded("objects")).toBe(false);
    expect(store.getCell(at(0, 2)).resolved).toBe(2);
    expect(store.getWorkbook().sheets[0]!.tables![0]!.range.end.row).toBe(3);
    store.dispose();
  });

  it("loads families on request with loadEngineFamilies", async () => {
    expect(isEngineFamilyLoaded("engineering")).toBe(false);

    await loadEngineFamilies(["engineering"]);

    expect(isEngineFamilyLoaded("engineering")).toBe(true);
  });

  it("tells nobody of a change when the code that keeps the document arrives", () => {
    const store = new SheetwriteStore(makeWorkbook(5));
    const events: ChangeEvent[] = [];
    store.on("change", (event) => events.push(event));

    expect(isEngineFamilyLoaded("memory")).toBe(false);
    load_now("memory");

    expect(isEngineFamilyLoaded("memory")).toBe(true);
    expect(events).toEqual([]);
    store.dispose();
  });

  it("loads an add-on's engine families before its setup runs", async () => {
    let loaded_at_setup: boolean | undefined;
    const addon: SheetwriteAddon = {
      name: "text-probe",
      engineFamilies: ["text"],
      setup() {
        loaded_at_setup = isEngineFamilyLoaded("text");
      },
    };

    await initSheetwrite({ addons: [addon] });

    expect(loaded_at_setup).toBe(true);
  });

  it("shows #GETTING_DATA until a formula's family arrives, then its value after one change event", async () => {
    expect(isEngineFamilyLoaded("stats")).toBe(false);
    const store = new SheetwriteStore(makeWorkbook(2));
    const addr = { sheet: "s1", row: 0, col: 0 };
    const events: ChangeEvent[] = [];
    const unsubscribe = store.on("change", (event) => events.push(event));
    try {
      const arrival = family_arrival(store);
      const set = store.applyTransaction({
        patches: [{ op: "set", addr, value: { kind: "formula", src: "=NORM.S.DIST(0, TRUE)" } }],
      });
      expect(set.status).toBe("applied");
      expect(store.getCell(addr).resolved).toBe(LOADING);

      await arrival;
      expect(isEngineFamilyLoaded("stats")).toBe(true);
      expect(store.getCell(addr).resolved).toBe(0.5);

      // Loading the family again changes nothing and sends no event.
      await loadEngineFamilies(["stats"]);
      expect(events.map((event) => event.transaction.patches.length)).toEqual([1, 0]);
    } finally {
      unsubscribe();
      store.dispose();
    }
  });

  it("asks for the family a formula needs once another one has arrived", async () => {
    expect(isEngineFamilyLoaded("dates")).toBe(false);
    expect(isEngineFamilyLoaded("math")).toBe(false);
    const store = new SheetwriteStore(makeWorkbook(2));
    const addr = { sheet: "s1", row: 0, col: 0 };
    // The branch that needs the math family is chosen by a function of the dates family.
    const src = "=IF(NETWORKDAYS.INTL(45000,45001)=2,DEGREES(PI()),0)";
    try {
      const dates = family_arrival(store);
      store.applyTransaction({ patches: [{ op: "set", addr, value: { kind: "formula", src } }] });
      expect(store.getCell(addr).resolved).toBe(LOADING);

      await dates;
      expect(store.getCell(addr).resolved).toBe(LOADING);
      await family_arrival(store);
      expect(store.getCell(addr).resolved).toBe(180);
    } finally {
      store.dispose();
    }
  });

  it("answers a search at once, and again when the search code arrives", async () => {
    const store = new SheetwriteStore(makeWorkbook(3));
    const at = (row: number, col: number) => ({ sheet: "s1", row, col });
    const search = () => [
      store.searchCells("s1", "é*"),
      store.searchCells("s1", "TRUE", { matchCase: true, wholeCell: true }),
      store.searchCells("s1", "a1", { columns: [1] }),
      [...store.searchCellsFlat("s1", "000000000000000000000", { lookIn: "values" })],
      store.searchCells("s1", ""),
    ];
    try {
      const { status } = store.applyTransaction({
        patches: [
          { op: "set", addr: at(0, 0), value: { kind: "literal", value: "École" } },
          { op: "set", addr: at(1, 0), value: { kind: "literal", value: true } },
          { op: "set", addr: at(1, 1), value: { kind: "formula", src: "=A1" } },
          { op: "set", addr: at(2, 1), value: { kind: "literal", value: 1e21 } },
          { op: "set", addr: at(2, 0), value: { kind: "literal", value: "🎉" } },
        ],
      });
      expect(status).toBe("applied");
      expect(isEngineFamilyLoaded("search")).toBe(false);

      const before = search();
      expect(before).toEqual([[at(0, 0)], [at(1, 0)], [at(1, 1)], [2, 1], []]);

      // An emoji is one `?` in JavaScript and two in the engine, so the open
      // search shows which of them answered.
      const found: number[] = [];
      const open_search = search_controller(store, found);
      open_search.openSession();
      open_search.search("??", { wholeCell: true });
      const found_when_gone: number[] = [];
      const gone_search = search_controller(store, found_when_gone);
      gone_search.search("??", { wholeCell: true });
      gone_search.destroy();

      // A second grid waits too, and one whose Find closes while it waits.
      const found_by_other: number[] = [];
      const other_search = search_controller(store, found_by_other);
      other_search.openSession();
      other_search.search("??", { wholeCell: true });
      const found_when_closed: number[] = [];
      const closed_search = search_controller(store, found_when_closed);
      closed_search.openSession();
      closed_search.search("??", { wholeCell: true });
      closed_search.clearSearch();
      closed_search.closeSession();
      const answers_at_close = [...found_when_closed];
      expect(found).toEqual([0]);
      expect(isEngineFamilyLoaded("search")).toBe(false);

      // Another module that arrives first leaves the searches waiting.
      load_now("database");
      expect(isEngineFamilyLoaded("search")).toBe(false);
      expect(found).toEqual([0]);

      // The searches asked for it.
      await loadEngineFamilies(["search"]);
      expect(search()).toEqual(before);
      expect(found).toEqual([0, 1]);
      expect(found_by_other).toEqual([0, 1]);
      expect(found_when_gone).toEqual([0]);
      expect(found_when_closed).toEqual(answers_at_close);
    } finally {
      store.dispose();
    }
  });

  it("computes a LAMBDA call without the lambda family, which only the helpers load", () => {
    expect(isEngineFamilyLoaded("lambda")).toBe(false);
    const store = new SheetwriteStore(makeWorkbook(2));
    const addr = { sheet: "s1", row: 0, col: 0 };
    try {
      const set = store.applyTransaction({
        patches: [{ op: "set", addr, value: { kind: "formula", src: "=LAMBDA(x,x+1)(1)" } }],
      });
      expect(set.status).toBe("applied");
      expect(store.getCell(addr).resolved).toBe(2);
      expect(isEngineFamilyLoaded("lambda")).toBe(false);
    } finally {
      store.dispose();
    }
  });

  it("keeps a store that only its own event would answer until its value has arrived", async () => {
    expect(isEngineFamilyLoaded("forecast")).toBe(false);
    const addr = { sheet: "s1", row: 0, col: 0 };
    const src = "=ROUND(FORECAST.ETS(7,{1;2;3;4;5;6},{1;2;3;4;5;6}),6)";

    /** Code without a grid: only the promise is left of the store. */
    async function value_of_new_store(): Promise<unknown> {
      const store = new SheetwriteStore(makeWorkbook(2));
      store.applyTransaction({ patches: [{ op: "set", addr, value: { kind: "formula", src } }] });
      while (store.getCell(addr).resolved === LOADING) await family_arrival(store);

      return store.getCell(addr).resolved;
    }

    const values = Array.from({ length: 20 }, value_of_new_store);
    Bun.gc(true);

    expect(await Promise.all(values)).toEqual(Array(20).fill(7));
  });

  it("keeps pivots in the workbook until the pivot family arrives, then computes them", async () => {
    expect(isEngineFamilyLoaded("pivot")).toBe(false);
    const pivot: PivotDefinition = {
      id: "sales",
      name: "Sales",
      source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } } },
      anchor: { row: 0, col: 0 },
      rows: [0],
      columns: [],
      values: [{ field: 1, aggregation: "SUM" }],
      columnTotals: false,
    };
    const columns = makeWorkbook(1).sheets[0]?.columns ?? [];
    const region = { table: "regions", column: "name" };
    const workbook: Workbook = {
      activeSheet: "report",
      dataModel: {
        relationships: [{ id: "region", from: { table: "sales", column: "region" }, to: region }],
      },
      sheets: [
        { id: "report", name: "Report", rowCount: 10, columns, pivots: [pivot] },
        { id: "data", name: "Data", rowCount: 10, columns },
      ],
    };
    const store = new SheetwriteStore(workbook);
    try {
      const arrival = family_arrival(store);
      const data = [
        ["Region", "Amount"],
        ["East", 10],
        ["West", 20],
        ["East", 5],
      ];
      const patches = data.flatMap((row, r) =>
        row.map((value, col): DocumentOp => ({
          op: "set",
          addr: { sheet: "data", row: r, col },
          value: { kind: "literal", value },
        })),
      );
      expect(store.applyTransaction({ patches }).status).toBe("applied");
      expect(store.getPivotResult("report", "sales")).toMatchObject({
        status: "unavailable",
        cells: [],
      });
      expect(store.getPivots("report")).toEqual([pivot]);
      expect(store.getRelationshipStatus("region")).toEqual({ status: "unavailable" });

      // A store with pivots asks for their family while it is built. Nothing but these events
      // would answer the promises, so nothing else holds the stores.
      const others = Array.from({ length: 20 }, () =>
        family_arrival(new SheetwriteStore(workbook)),
      );
      Bun.gc(true);

      await arrival;
      await Promise.all(others);
      await loadEngineFamilies(["pivot", "objects"]);
      expect(store.getRelationshipStatus("region")).toEqual({ status: "missingTable" });
      expect(store.getPivotResult("report", "sales")).toMatchObject({
        status: "ok",
        cells: ["Row Labels", "Sum of Amount", "East", 15, "West", 20, "Grand Total", 35],
      });
      expect(store.getPivotFields("report", "sales")).toEqual([
        { index: 0, header: "Region", type: "text", automaticDateGroups: [] },
        { index: 1, header: "Amount", type: "number", automaticDateGroups: [] },
      ]);
    } finally {
      store.dispose();
    }
  });

  it("loads what a saved document needs when it opens, before anybody edits", async () => {
    expect(isEngineFamilyLoaded("array")).toBe(false);
    const blank = new SheetwriteStore(makeWorkbook(2));
    const addr = { sheet: "s1", row: 0, col: 0 };
    blank.applyTransaction({
      patches: [{ op: "set", addr, value: { kind: "formula", src: "=LATER" } }],
    });
    const saved = JSON.stringify(blank.exportSnapshot()).replace("=LATER", "=SUM(SEQUENCE(4))");
    blank.dispose();

    const store = SheetwriteStore.fromSnapshot(JSON.parse(saved));
    try {
      expect(store.getCell(addr).resolved).toBe(LOADING);
      await family_arrival(store);
      expect(store.getCell(addr).resolved).toBe(10);
    } finally {
      store.dispose();
    }
  });
});
