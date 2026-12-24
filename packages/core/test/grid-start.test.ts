import { afterEach, beforeEach, expect, it } from "bun:test";

import { createGridController } from "../src/adapter.js";
import { createGrid, type Grid } from "../src/index.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { makeWorkbook } from "./fixtures.js";

let restore_canvas: () => void;
let grid: Grid | undefined;
beforeEach(() => {
  restore_canvas = installCanvasTestStubs();
});
afterEach(() => {
  grid?.destroy();
  grid = undefined;
  document.body.replaceChildren();
  restore_canvas();
});

function mount_host(): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  return host;
}

/** A column of numbers with one text that is none, which the grid tells the app about. */
function unreadable_data() {
  const workbook = makeWorkbook(3);
  const key = workbook.sheets[0]?.columns[1]?.key ?? "";
  return {
    workbook,
    data: {
      rowCount: 3,
      columns: { [key]: ["5.5", "£x", "7"] },
      columnTypes: { [key]: "number" as const },
    },
  };
}

it("tells a listener added right after createGrid what happened during the start, once", async () => {
  const problems: string[] = [];
  const selections: unknown[] = [];

  grid = await createGrid(mount_host(), unreadable_data());
  grid.on("data-problem", (problem) => problems.push(problem.code));
  grid.on("selection", ({ selection }) => selections.push(selection));
  grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
  expect(selections).toHaveLength(1);

  await Bun.sleep(1);
  expect(problems).toHaveLength(1);
  expect(selections).toHaveLength(1);
});

it("gives a controller's handlers what happened during the start before it resolves", async () => {
  const problems: string[] = [];
  const controller = await createGridController(mount_host(), unreadable_data(), {
    onDataProblem: (problem) => problems.push(problem.code),
  });
  grid = controller.grid;

  expect(problems).toHaveLength(1);
});

it("installs the add-ons before it makes the grid", async () => {
  const order: string[] = [];
  const addon = {
    name: "order-of-the-start",
    setup: () => order.push("setup"),
    grid: () => void order.push("grid"),
  };
  grid = await createGrid(mount_host(), {
    workbook: makeWorkbook(2),
    engine: { addons: [addon], preload: ["stats"] },
  });

  expect(order).toEqual(["setup", "grid"]);
});
