import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { buildGridController } from "../src/grid-controller.js";
import { type GridControllerHandlers } from "../src/grid-controller.js";
import { initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Column, GridEvents, Workbook } from "../src/types.js";
import { mountHost } from "./fixtures.js";

let restore_stubs: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(() => {
  restore_stubs();
});

/** A grid wide enough for the 4,096-cell selection a command-state snapshot is bounded to. */
function wide_workbook(row_count: number, column_count: number): Workbook {
  return {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet 1",
        rowCount: row_count,
        columns: Array.from({ length: column_count }, (_, index): Column => ({
          key: `c${index}`,
          header: `Column ${index + 1}`,
          width: 120,
        })),
      },
    ],
  };
}

describe("buildGridController command-state subscriptions", () => {
  it("picks up a live handler before a direct grid emission", async () => {
    const host = mountHost();
    const handlers: GridControllerHandlers = {};
    const controller = buildGridController(host, { workbook: wide_workbook(4, 2) }, handlers);
    const events: Array<GridEvents["command-state-change"]> = [];

    controller.grid.setReadOnly(true);
    expect(events).toHaveLength(0);

    handlers.onCommandStateChange = (event) => events.push(event);
    // An empty-history undo queues an emission without any store change first.
    controller.grid.undo();
    // The grid queues that emission on the microtask queue; one turn flushes it.
    await Promise.resolve();
    expect(events).toHaveLength(1);

    controller.grid.setReadOnly(false);
    expect(events).toHaveLength(2);

    controller.destroy();
  });
});
