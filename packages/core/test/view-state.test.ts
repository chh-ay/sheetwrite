import { describe, expect, it } from "bun:test";

import type { CellStore } from "@sheetwrite/wasm";

import type { RowRun } from "../src/store/row-runs.slop.js";
import { SheetRegistry } from "../src/store/sheet-registry.js";
import type { SheetRows } from "../src/store/sheet-rows.slop.js";
import { StoreViewState } from "../src/store/view-state.js";
import type { Workbook } from "../src/types.js";

function sheet_registry(
  document: Workbook,
  handles: ReadonlyArray<[string, number]>,
): SheetRegistry {
  const sheets = new SheetRegistry(document);
  for (const [sheet, handle] of handles) sheets.handles.set(sheet, handle);
  return sheets;
}

function workbook(row_count: number): Workbook {
  return {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet 1",
        rowCount: row_count,
        columns: [{ key: "value", header: "Value", width: 100 }],
        sortKeys: [{ col: 0, ascending: true }],
      },
    ],
  };
}

const rows_with = (runs: RowRun[]): SheetRows => ({ runs: () => runs }) as unknown as SheetRows;

function sorted_view(
  row_count: number,
  initial_order: readonly number[],
): {
  readonly workbook: Workbook;
  readonly view: StoreViewState;
  setOrder(order: readonly number[]): void;
} {
  const document = workbook(row_count);
  let order = Uint32Array.from(initial_order);
  const wasm = {
    sortRowsMulti: () => order,
  } as unknown as CellStore;
  const view = new StoreViewState(wasm, sheet_registry(document, [["s1", 0]]), rows_with([]));
  view.filtersChanged("s1");
  return {
    workbook: document,
    view,
    setOrder(next) {
      order = Uint32Array.from(next);
      view.filtersChanged("s1");
    },
  };
}

describe("StoreViewState packed inverse index", () => {
  it("attributes exact packed order and inverse-index byte lengths", () => {
    const { view } = sorted_view(6, [5, 1, 3]);
    const order = view.resourceOwners().find((owner) => owner.owner === "js.view.order")!;
    expect(order).toMatchObject({ logicalBytes: 12, allocatedBytes: 12, entries: 3 });
    expect(
      view.resourceOwners().find((owner) => owner.owner === "js.view.inverse-index"),
    ).toMatchObject({ logicalBytes: 0, allocatedBytes: 0, entries: 0 });

    expect(view.viewRowOf("s1", 5)).toBe(0);
    expect(
      view.resourceOwners().find((owner) => owner.owner === "js.view.inverse-index"),
    ).toMatchObject({ logicalBytes: 24, allocatedBytes: 24, entries: 6 });

    view.dispose();
    expect(
      view
        .resourceOwners()
        .filter((owner) => owner.owner.startsWith("js.view."))
        .every((owner) => owner.logicalBytes === 0 && owner.entries === 0),
    ).toBe(true);
  });

  it("maps collapsed groups and explicitly rejects layouts wider than the sentinel", () => {
    const document = workbook(6);
    const sheet = document.sheets[0]!;
    sheet.sortKeys = [];
    const collapsed: RowRun = {
      first: 2,
      last: 4,
      height: undefined,
      depth: 1,
      hidden: true,
      belowCollapsed: false,
    };
    const registry = sheet_registry(document, [["s1", 0]]);
    const view = new StoreViewState({} as CellStore, registry, rows_with([collapsed]));
    view.hiddenRowsChanged("s1");

    expect(Array.from(view.order("s1") ?? [])).toEqual([0, 1, 5]);
    expect(view.viewRowOf("s1", 0)).toBe(0);
    expect(view.viewRowOf("s1", 5)).toBe(2);
    expect(view.viewRowOf("s1", 2)).toBeNull();
    expect(view.viewRowOf("s1", 4)).toBeNull();

    const oversized = sorted_view(0x1_0000_0000, [0]);
    expect(() => oversized.view.viewRowOf("s1", 0)).toThrow(
      expect.objectContaining({ code: "resource-limit", operation: "store" }),
    );
  });

  it("rejects out-of-bounds and duplicate view rows instead of creating coordinate aliases", () => {
    const out_of_bounds = sorted_view(3, [0, 3]);
    expect(() => out_of_bounds.view.viewRowOf("s1", 0)).toThrow(RangeError);

    const dense_duplicate = sorted_view(3, [0, 1, 1]);
    expect(() => dense_duplicate.view.viewRowOf("s1", 0)).toThrow(RangeError);

    const sparse_duplicate = sorted_view(1_000_000, [0, 8, 0]);
    expect(() => sparse_duplicate.view.viewRowOf("s1", 0)).toThrow(RangeError);
  });
});
