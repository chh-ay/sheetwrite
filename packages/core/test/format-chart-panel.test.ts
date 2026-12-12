import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { createGrid, initSheetwrite } from "../src/grid.js";
import { openChartElements } from "../src/panels/chart-elements.js";
import { type ChartFormatElement, formatChartPanel } from "../src/panels/format-chart-panel.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { ChartDefinition, Grid } from "../src/types.js";

let restore: () => void;
const grids: Grid[] = [];

beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

const REF = { sheet: "s", id: "c" };

function chart(kind: ChartDefinition["kind"]): ChartDefinition {
  return {
    id: "c",
    kind,
    anchor: { row: 0, col: 3, offsetX: 0, offsetY: 0, width: 400, height: 300 },
    series: [
      {
        name: "Sales",
        values: { sheet: "s", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
      },
    ],
  };
}

/** A grid with chart `c` of `kind` on sheet `s`. */
function grid_with(kind: ChartDefinition["kind"]): Grid {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGrid(host, {
    workbook: {
      activeSheet: "s",
      sheets: [
        {
          id: "s",
          name: "Sales",
          rowCount: 10,
          columns: Array.from({ length: 8 }, (_, index) => ({
            key: `c${index}`,
            header: "",
            width: 80,
            type: "number" as const,
          })),
          charts: [chart(kind)],
        },
      ],
    },
  });
  grids.push(grid);
  return grid;
}

const read = (grid: Grid) => grid.getCharts("s")[0];

/** The Format pane of chart `c` on `element`, rendered into the page; picks go to `picked`. */
function pane(grid: Grid, element: ChartFormatElement, picked: ChartFormatElement[] = []) {
  const body = document.createElement("div");
  document.body.appendChild(body);
  formatChartPanel(grid, REF, element, (next) => picked.push(next)).render(body);
  const control = (key: string) => {
    const found = body.querySelector<HTMLInputElement>(`[data-focus-key="${key}"]`);
    if (found === null) throw new Error(`no control ${key}`);
    return found;
  };
  return {
    body,
    choose(key: string, value: string) {
      const target = control(key);
      target.value = value;
      target.dispatchEvent(new Event("change", { bubbles: true }));
    },
    type(key: string, text: string) {
      const target = control(key);
      target.value = text;
      target.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    },
    check(key: string, on: boolean) {
      const target = control(key);
      target.checked = on;
      target.dispatchEvent(new Event("change", { bubbles: true }));
    },
    error: (key: string) =>
      control(key).closest(".sheetwrite-panel-field")?.querySelector(".sheetwrite-panel-error")
        ?.textContent ?? "",
  };
}

describe("Format pane", () => {
  it("formats the chart area's fill and border, each change one step", () => {
    const grid = grid_with("column");
    const format = pane(grid, "chartArea");

    format.choose("fill", "none");
    expect(read(grid)?.chartArea).toEqual({ fill: "none" });
    format.choose("line", "solid");
    expect(read(grid)?.chartArea).toEqual({ fill: "none", line: { color: "accent1" } });

    const solid = pane(grid, "chartArea");
    solid.type("line-width", "1.5");
    solid.choose("dash", "dash");
    expect(read(grid)?.chartArea?.line).toEqual({ color: "accent1", width: 1.5, dash: "dash" });
    grid.undo();
    expect(read(grid)?.chartArea?.line).toEqual({ color: "accent1", width: 1.5 });
  });

  it("sets the value axis's bounds, gridlines, label position and number format, and refuses a minimum over the maximum", () => {
    const grid = grid_with("column");
    const format = pane(grid, "y");

    format.type("axis-max", "50");
    format.type("axis-major", "10");
    format.check("gridlines-minor", true);
    format.check("gridlines-major", false);
    format.choose("axis-label-position", "high");
    format.type("number-format", "0.0");
    expect(read(grid)?.axes?.y).toEqual({
      max: 50,
      majorUnit: 10,
      minorGridlines: true,
      majorGridlines: false,
      labelPosition: "high",
      numberFormat: "0.0",
    });

    format.type("axis-min", "60");
    expect(format.error("axis-min")).not.toBe("");
    expect(read(grid)?.axes?.y?.min).toBeUndefined();
  });

  it("formats a line series's line, marker and data labels, and picks another element", () => {
    const grid = grid_with("line");
    const picked: ChartFormatElement[] = [];
    const format = pane(grid, "series-0", picked);

    // Marker Options › Built-in shows its Type and Size, as Excel's pane does.
    format.choose("marker-kind", "builtIn");
    format.choose("marker-type", "diamond");
    format.type("marker-size", "7");
    format.choose("markerfill", "none");
    format.choose("line-compound", "double");
    format.choose("line-cap", "flat");
    format.check("line-smooth", true);
    format.check("label-value", true);
    format.choose("label-position", "above");
    expect(read(grid)?.series[0]).toMatchObject({
      marker: { symbol: "diamond", size: 7, fill: "none" },
      line: { compound: "double", cap: "flat" },
      smooth: true,
      dataLabels: { value: true, position: "above" },
    });

    format.choose("marker-kind", "none");
    expect(read(grid)?.series[0]?.marker).toEqual({ symbol: "none" });

    format.choose("format-element", "plotArea");
    expect(picked).toEqual(["plotArea"]);
  });

  it("sets the font of the chart, its title and an axis, and refuses a size past 400 points", () => {
    const grid = grid_with("column");
    grid.setChart({ ...chart("column"), title: "Sales" }, "s");

    const title = pane(grid, "title");
    title.type("font-size", "20");
    title.check("font-bold", true);
    expect(read(grid)?.titleText).toEqual({ size: 20, bold: true });

    const area = pane(grid, "chartArea");
    area.choose("font-color", "accent2");
    expect(read(grid)?.text).toEqual({ color: "accent2" });

    const axis = pane(grid, "y");
    axis.type("font-size", "500");
    expect(axis.error("font-size")).toBe("Enter a size from 1 to 400 points.");
    axis.check("font-italic", true);
    expect(read(grid)?.axes?.y).toEqual({ text: { italic: true } });
  });

  it("sets a doughnut's Doughnut Hole Size and refuses one past 90%", () => {
    const grid = grid_with("doughnut");
    const format = pane(grid, "series-0");

    format.type("series-holeSize", "95");
    expect(format.error("series-holeSize")).toBe("Enter a whole number from 1 to 90.");
    format.type("series-holeSize", "50");
    expect(read(grid)?.holeSize).toBe(50);
  });
});

describe("Chart Elements", () => {
  it("shows and hides elements, and Escape closes the flyout", () => {
    const grid = grid_with("pie");
    const anchor = document.createElement("button");
    document.body.appendChild(anchor);
    let more = 0;
    openChartElements(grid, REF, anchor, () => (more += 1));
    const flyout = document.querySelector(".sheetwrite-chart-elements");
    const labels = [...(flyout?.querySelectorAll("label") ?? [])].map((row) => row.textContent);
    // A pie has no axes, so Excel offers no axis titles or gridlines.
    expect(labels).toEqual(["Chart Title", "Data Labels", "Legend"]);

    const box = flyout?.querySelectorAll("input")[1];
    if (!box) throw new Error("no Data Labels box");
    box.checked = true;
    box.dispatchEvent(new Event("change", { bubbles: true }));
    expect(read(grid)?.dataLabels).toEqual({ category: true, percent: true });

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(document.querySelector(".sheetwrite-chart-elements")).toBe(null);

    openChartElements(grid, REF, anchor, () => (more += 1));
    document.querySelector<HTMLButtonElement>(".sheetwrite-chart-elements button")?.click();
    expect(more).toBe(1);
  });
});
