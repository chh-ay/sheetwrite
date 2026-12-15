import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { listFunctions } from "../src/functions.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellScalar, ChartDefinition, DocumentOp, Range, Workbook } from "../src/types.js";

let restore: () => void;
const grids: GridImpl[] = [];

const RIBBON_MODULE = "../src/ribbon/ribbon.js";

beforeAll(async () => {
  await initSheetwrite();
  await import(RIBBON_MODULE);
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

const CELLS: CellScalar[][] = [
  [null, "North", "South"],
  ["Jan", 1, 2],
  ["Feb", 3, 4],
];

async function setup(read_only = false) {
  const columns = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"].map((key) => ({
    key,
    header: key.toUpperCase(),
    type: "text" as const,
    width: 100,
  }));
  const workbook: Workbook = {
    activeSheet: "s1",
    sheets: [{ id: "s1", name: "Sheet1", rowCount: 20, columns }],
  };
  const store = new SheetwriteStore(workbook);
  const host = document.createElement("div");
  const size = { width: 900 };
  Object.defineProperties(host, {
    clientWidth: { get: () => size.width },
    clientHeight: { value: 500 },
  });
  document.body.appendChild(host);
  const grid = new GridImpl(host, { workbook, readOnly: false, config: { ribbon: true } }, store);
  grids.push(grid);
  // Await the ribbon's lazy mount, but do not load the panels.
  await import(RIBBON_MODULE);

  const patches = CELLS.flatMap((row, r) =>
    row.map((value, col): DocumentOp => ({
      op: "set",
      addr: { sheet: "s1", row: r, col },
      value: { kind: "literal", value },
    })),
  );
  expect(grid.applyTransaction({ patches }).status).toBe("applied");
  if (read_only) grid.setReadOnly(true);

  // Count the grid operations each panel action makes.
  const set_chart = grid.setChart.bind(grid);
  const chart_ops: ChartDefinition[] = [];
  grid.setChart = (chart, sheet) => {
    chart_ops.push(structuredClone(chart));
    return set_chart(chart, sheet);
  };

  const scope = ".sheetwrite-ribbon-panel:not([hidden])";
  const control = (label: string): HTMLButtonElement => {
    const element = host.querySelector<HTMLButtonElement>(`${scope} [aria-label="${label}"]`);
    if (element === null) throw new Error(`no ribbon control "${label}"`);
    return element;
  };
  const open_tab = (name: string): void => {
    const tab = [...host.querySelectorAll<HTMLElement>('[role="tab"]')].find(
      (candidate) => candidate.textContent === name,
    );
    if (tab === undefined) throw new Error(`no ribbon tab "${name}"`);
    tab.click();
  };
  const panel = (): HTMLElement | null => host.querySelector(".sheetwrite-panel");
  const field = (label: string): HTMLInputElement => {
    const labels = [...host.querySelectorAll<HTMLElement>(".sheetwrite-panel-field")];
    const match = labels.find(
      (candidate) => candidate.querySelector(".sheetwrite-panel-label")?.textContent === label,
    );
    const input = match?.querySelector<HTMLInputElement>("input, [role=combobox]");
    if (input == null) throw new Error(`no panel field "${label}"`);
    return input;
  };
  const key = (target: Element, name: string) =>
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }),
    );
  const press = (target: Element) =>
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  const select_range = (r0: number, c0: number, r1: number, c1: number) =>
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } },
    });
  return {
    grid,
    host,
    size,
    chartOps: chart_ops,
    control,
    openTab: open_tab,
    panel,
    field,
    key,
    press,
    selectRange: select_range,
  };
}

const range = (r0: number, c0: number, r1: number, c1: number) => ({
  sheet: "s1",
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});

/** Insert › Chart over A1:C3, which has text headers on both edges. */
async function inserted_chart() {
  const context = await setup();
  context.openTab("Insert");
  context.selectRange(0, 0, 2, 2);
  context.press(context.control("Chart"));
  // Wait for the same pending load and let the button's command finish.
  await loadPanels(context.grid);
  await Promise.resolve();
  return context;
}
it("manages formula names through undo and remote changes", async () => {
  const { grid, host, control, openTab: open_tab, field, press } = await setup();
  open_tab("Formulas");
  press(control("Name Manager"));
  await loadPanels(grid);
  await Promise.resolve();
  const save = host.querySelector<HTMLButtonElement>('[data-focus-key="save-name"]');
  if (save === null) throw new Error("missing name save button");
  // Excel refuses a cell reference as a new name, though the store keeps one from a 0.7 document.
  field("Name").value = "R1C1";
  field("Refers to").value = "=0.2";
  press(save);
  expect(grid.store.getWorkbook().namedRanges ?? []).toEqual([]);
  field("Name").value = "Rate";
  press(save);
  expect(grid.store.getWorkbook().namedRanges).toEqual([{ name: "Rate", formula: "=0.2" }]);

  const edit = host.querySelector<HTMLButtonElement>('[aria-label="Edit Rate (Workbook)"]');
  if (edit === null) throw new Error("missing name edit button");
  press(edit);
  field("Refers to").value = "=0.3";
  const edit_save = host.querySelector<HTMLButtonElement>('[data-focus-key="save-name"]');
  if (edit_save === null) throw new Error("missing edit save button");
  press(edit_save);
  expect(grid.store.getWorkbook().namedRanges?.[0]?.formula).toBe("=0.3");
  grid.undo();
  expect(grid.store.getWorkbook().namedRanges?.[0]?.formula).toBe("=0.2");

  expect(
    grid.applyRemoteOperations([
      { op: "setNamedRange", namedRange: { name: "Other", formula: "=7" } },
    ]).status,
  ).toBe("applied");
  expect(host.querySelector('[aria-label="Edit Other (Workbook)"]')).not.toBeNull();
  const remove = host.querySelector<HTMLButtonElement>('[aria-label="Delete Other (Workbook)"]');
  if (remove === null) throw new Error("missing name delete button");
  press(remove);
  expect(grid.store.getWorkbook().namedRanges?.map((name) => name.name)).toEqual(["Rate"]);
  grid.undo();
  expect(grid.store.getWorkbook().namedRanges?.map((name) => name.name)).toEqual(["Rate", "Other"]);
});

it("lists names A to Z, so an undone sheet removal moves none", async () => {
  const { grid, host, control, openTab: open_tab, press } = await setup();
  expect(grid.addSheet({ id: "other", name: "Other", rowCount: 5 }).status).toBe("applied");
  const other = { sheet: "other", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } };
  expect(
    grid.applyTransaction({
      patches: [
        { op: "setNamedRange", namedRange: { name: "rate", formula: "=0.2" } },
        { op: "setNamedRange", namedRange: { name: "Area", range: other } },
        { op: "setNamedRange", namedRange: { name: "Total", formula: "=1" } },
        { op: "setNamedRange", namedRange: { name: "Total", scope: "s1", formula: "=2" } },
      ],
    }).status,
  ).toBe("applied");
  open_tab("Formulas");
  press(control("Name Manager"));
  await loadPanels(grid);
  await Promise.resolve();
  const listed = (): (string | null)[] =>
    [...host.querySelectorAll('.sheetwrite-panel [aria-label^="Edit "]')].map((edit) =>
      edit.getAttribute("aria-label"),
    );
  const sorted = [
    "Edit Area (Workbook)",
    "Edit rate (Workbook)",
    "Edit Total (Workbook)",
    "Edit Total (Sheet1)",
  ];
  expect(listed()).toEqual(sorted);

  expect(grid.removeSheet("other").status).toBe("applied");
  expect(listed()).toEqual(sorted.slice(1));
  grid.undo();
  expect(listed()).toEqual(sorted);
});

it("lists the chart types under Insert › Chart and inserts the picked type in one step", async () => {
  const {
    grid,
    host,
    chartOps: chart_ops,
    control,
    openTab: open_tab,
    press,
    selectRange: select_range,
  } = await setup();
  open_tab("Insert");
  select_range(0, 0, 2, 2);

  press(control("Chart options"));
  const items = [
    ...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon-popup [role="menuitem"]'),
  ];
  // Excel's Insert menus list each cartesian kind's Clustered, Stacked and 100% Stacked types.
  expect(items.map((item) => item.textContent)).toEqual([
    "Column",
    "Stacked Column",
    "100% Stacked Column",
    "Bar",
    "Stacked Bar",
    "100% Stacked Bar",
    "Line",
    "Stacked Line",
    "100% Stacked Line",
    "Area",
    "Stacked Area",
    "100% Stacked Area",
    "Pie",
    "Doughnut",
    "Scatter",
    "Radar",
    "Radar with Markers",
    "Filled Radar",
    "Clustered Column - Line",
    "Clustered Column - Line on Secondary Axis",
    "Stacked Area - Clustered Column",
    "Custom Combination",
  ]);
  expect(items.map((item) => item.querySelector<HTMLElement>("[data-icon]")?.dataset.icon)).toEqual(
    [
      "chartColumn",
      "chartColumnStacked",
      "chartColumnPercent",
      "chartBar",
      "chartBarStacked",
      "chartBarPercent",
      "chartLine",
      "chartLineStacked",
      "chartLinePercent",
      "chartArea",
      "chartAreaStacked",
      "chartAreaPercent",
      "chartPie",
      "chartDoughnut",
      "chartScatter",
      "chartRadar",
      "chartRadarMarkers",
      "chartRadarFilled",
      "chartComboColumnLine",
      "chartComboColumnLineSecondary",
      "chartComboAreaColumn",
      "chartComboCustom",
    ],
  );

  const line = items.find((item) => item.textContent === "Line");
  if (line === undefined) throw new Error("no Line item");
  press(line);
  await loadPanels(grid);
  await Promise.resolve();

  expect(chart_ops.map((chart) => chart.kind)).toEqual(["line"]);
  expect(grid.getCharts("s1").map((chart) => chart.kind)).toEqual(["line"]);
  grid.undo();
  expect(grid.getCharts("s1")).toEqual([]);
});

it("splits the selection into categories and series as Excel does", async () => {
  // Each case writes its cells from A1, selects them (or `ranges`) and inserts
  // a chart. `dates` formats the first column, or row, below its header as dates.
  const inserted = async (
    cells: readonly (readonly CellScalar[])[],
    options: { dates?: "column" | "row"; ranges?: Range[] } = {},
  ) => {
    const { grid, host, selectRange: select_range } = await setup();
    const is_date = (r: number, col: number) =>
      options.dates === "column"
        ? col === 0 && r > 0
        : options.dates === "row" && r === 0 && col > 0;
    const patches = cells.flatMap((row, r) =>
      row.map((value, col): DocumentOp => ({
        op: "set",
        addr: { sheet: "s1", row: r, col },
        value: { kind: "literal", value },
        ...(is_date(r, col) ? { style: { numberFormat: "yyyy-mm-dd" } } : {}),
      })),
    );
    expect(grid.applyTransaction({ patches }).status).toBe("applied");
    if (options.ranges === undefined) {
      select_range(0, 0, cells.length - 1, (cells[0]?.length ?? 1) - 1);
    } else {
      grid.setSelection({ kind: "multi", ranges: options.ranges });
    }
    expect((await loadPanels(grid)).insertChart(grid)).toBe(true);

    const inputs = host.querySelectorAll<HTMLInputElement>(".sheetwrite-panel-series input");
    return {
      series: grid.getCharts("s1")[0]?.series,
      fields: [...inputs].map((input) => input.value),
    };
  };
  const column_series = (col: number, last: number, categories: boolean) => ({
    nameRange: range(0, col, 0, col),
    values: range(1, col, last, col),
    ...(categories ? { categories: range(1, 0, last, 0) } : {}),
  });
  const days = Array.from({ length: 11 }, (_, index) => 46023 + index);

  // Leading columns of dates or text under a header hold the categories, one level each.
  const dated = await inserted(
    [["Date", "Units", "Revenue"], ...days.map((day, index) => [day, index, index * 10])],
    { dates: "column" },
  );
  expect(dated.series).toEqual([column_series(1, 11, true), column_series(2, 11, true)]);
  expect(dated.fields).toEqual(["=B1", "B2:B12", "A2:A12", "=C1", "C2:C12", "A2:A12"]);
  const named = await inserted([
    ["Store", "Units", "Revenue"],
    ...days.map((_, index) => [`Store ${index}`, index, index * 10]),
  ]);
  expect(named.series).toEqual([column_series(1, 11, true), column_series(2, 11, true)]);
  const levels = await inserted([
    ["Region", "Store", "Units"],
    ["East", "North", 1],
    ["East", "South", 2],
    ["West", "North", 3],
  ]);
  expect(levels.series).toEqual([
    { nameRange: range(0, 2, 0, 2), values: range(1, 2, 3, 2), categories: range(1, 0, 3, 1) },
  ]);

  // Numbers under a text header are a series; under a blank corner, categories.
  const numbers = await inserted([
    ["Year", "Units", "Revenue"],
    ...days.map((_, index) => [2015 + index, index, index * 10]),
  ]);
  expect(numbers.series).toEqual([0, 1, 2].map((col) => column_series(col, 11, false)));
  const blank_corner = await inserted([
    [null, "Units"],
    [2024, 5],
    [2025, 7],
    [2026, 9],
  ]);
  expect(blank_corner.series).toEqual([column_series(1, 3, true)]);

  // More columns than rows: each row is a series, named by its first cell.
  const by_row = await inserted([
    ["Region", "Q1", "Q2", "Q3", "Q4"],
    ["North", 1, 2, 3, 4],
    ["South", 5, 6, 7, 8],
  ]);
  expect(by_row.series).toEqual(
    [1, 2].map((row) => ({
      nameRange: range(row, 0, row, 0),
      values: range(row, 1, row, 4),
      categories: range(0, 1, 0, 4),
    })),
  );

  // Ranges with the same rows are one table, their columns in selection order:
  // Date, Units and Revenue from A, E and G, without the columns between them.
  const header = ["Date", "Store", "Region", "Cost", "Units", "Price", "Revenue"];
  const table = [
    header,
    ...days.map((day, index) => [day, `Store ${index}`, "East", index * 3, index, 12, index * 12]),
  ];
  const picked = await inserted(table, {
    dates: "column",
    ranges: [range(0, 0, 11, 0), range(0, 4, 11, 4), range(0, 6, 11, 6)],
  });
  expect(picked.series).toEqual([column_series(4, 11, true), column_series(6, 11, true)]);
  expect(picked.fields).toEqual(["=E1", "E2:E12", "A2:A12", "=G1", "G2:G12", "A2:A12"]);

  // Ranges with the same columns are one table too, their rows in selection order.
  const transposed = header.map((label, index) => [
    label,
    ...table.slice(1).map((row) => row[index] ?? null),
  ]);
  const picked_rows = await inserted(transposed, {
    dates: "row",
    ranges: [range(0, 0, 0, 11), range(4, 0, 4, 11), range(6, 0, 6, 11)],
  });
  expect(picked_rows.series).toEqual(
    [4, 6].map((row) => ({
      nameRange: range(row, 0, row, 0),
      values: range(row, 1, row, 11),
      categories: range(0, 1, 0, 11),
    })),
  );
  expect(picked_rows.fields).toEqual(["=A5", "B5:L5", "B1:L1", "=A7", "B7:L7", "B1:L1"]);

  // Ranges that do not line up are a table each, split in turn.
  const apart = await inserted(table, { ranges: [range(0, 3, 5, 4), range(0, 6, 8, 6)] });
  expect(apart.series).toEqual([
    { nameRange: range(0, 3, 0, 3), values: range(1, 3, 5, 3) },
    { nameRange: range(0, 4, 0, 4), values: range(1, 4, 5, 4) },
    { nameRange: range(0, 6, 0, 6), values: range(1, 6, 8, 6) },
  ]);
});

it("commits each chart kind, title and legend change as one setChart", async () => {
  const { grid, chartOps: chart_ops, host, field, key, press } = await inserted_chart();
  chart_ops.length = 0;

  const bar = host.querySelector<HTMLElement>('[role="radio"][data-kind="bar"]');
  if (bar === null) throw new Error("no Bar kind");
  press(bar);
  expect(chart_ops.map((chart) => chart.kind)).toEqual(["bar"]);
  expect(bar.getAttribute("aria-checked")).toBe("true");

  // Arrow keys move through the radio group and select as they go: Bar, then Stacked Bar.
  key(bar, "ArrowRight");
  expect(chart_ops.map((chart) => [chart.kind, chart.grouping])).toEqual([
    ["bar", undefined],
    ["bar", "stacked"],
  ]);
  expect((document.activeElement as HTMLElement).dataset.grouping).toBe("stacked");

  const title = field("Chart title");
  title.focus();
  title.value = "Sales";
  key(title, "Enter");
  expect(chart_ops).toHaveLength(3);
  expect(chart_ops.at(-1)?.title).toBe("Sales");
  // Blur after Enter commits nothing new: the value did not change.
  title.blur();
  expect(chart_ops).toHaveLength(3);

  const y_title = field("Vertical axis title");
  y_title.focus();
  y_title.value = "Units";
  y_title.blur();
  expect(chart_ops).toHaveLength(4);
  expect(chart_ops.at(-1)?.axes).toEqual({ yTitle: "Units" });

  const legend = field("Legend position");
  legend.value = "bottom";
  legend.dispatchEvent(new Event("change", { bubbles: true }));
  expect(chart_ops).toHaveLength(5);
  expect(grid.getCharts("s1")[0]?.legend).toBe("bottom");

  legend.value = "";
  legend.dispatchEvent(new Event("change", { bubbles: true }));
  expect(grid.getCharts("s1")[0]).not.toHaveProperty("legend");
});

// Excel's Change Chart Type lists each kind's Clustered, Stacked and 100% Stacked types.
it("switches a chart to Stacked and 100% Stacked types and back", async () => {
  const { grid, host, press } = await inserted_chart();
  const radio = (selector: string): HTMLElement => {
    const found = host.querySelector<HTMLElement>(`[role="radio"]${selector}`);
    if (found === null) throw new Error(`no ${selector} type`);
    return found;
  };

  press(radio('[data-kind="column"][data-grouping="percentStacked"]'));
  expect(grid.getCharts("s1")[0]).toMatchObject({ kind: "column", grouping: "percentStacked" });
  press(radio('[data-kind="area"][data-grouping="stacked"]'));
  expect(grid.getCharts("s1")[0]).toMatchObject({ kind: "area", grouping: "stacked" });
  expect(radio('[data-kind="area"][data-grouping="stacked"]').getAttribute("aria-checked")).toBe(
    "true",
  );
  press(radio('[data-kind="area"]:not([data-grouping])'));
  expect(grid.getCharts("s1")[0]?.kind).toBe("area");
  expect(grid.getCharts("s1")[0]).not.toHaveProperty("grouping");
});

// Excel 16.0.20625's Insert › Radar puts the legend at the top; Radar with Markers gives each
// series its automatic marker, Filled Radar fills the series and Radar draws lines alone.
it("inserts a radar with its legend at the top and switches between the radar types", async () => {
  const {
    grid,
    host,
    control,
    openTab: open_tab,
    press,
    selectRange: select_range,
  } = await setup();
  open_tab("Insert");
  select_range(0, 0, 2, 2);
  press(control("Chart options"));
  const item = [
    ...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon-popup [role="menuitem"]'),
  ].find((entry) => entry.textContent === "Radar with Markers");
  if (item === undefined) throw new Error("no Radar with Markers item");
  press(item);
  await loadPanels(grid);
  await Promise.resolve();
  const chart = () => grid.getCharts("s1")[0];
  expect(chart()).toMatchObject({ kind: "radar", legend: "top" });
  expect(chart()?.series.map((series) => series.marker)).toEqual([{}, {}]);

  const radio = (style: string | null): HTMLElement => {
    const selector =
      style === null
        ? '[data-kind="radar"]:not([data-radar-style])'
        : `[data-kind="radar"][data-radar-style="${style}"]`;
    const found = host.querySelector<HTMLElement>(`[role="radio"]${selector}`);
    if (found === null) throw new Error(`no radar ${style} type`);
    return found;
  };
  expect(radio("markers").getAttribute("aria-checked")).toBe("true");
  // The panel opens on the checked type, the group's one tab stop, not on the first tile.
  expect((document.activeElement as HTMLElement | null)?.dataset.focusKey).toBe(
    "kind-radar-markers",
  );
  press(radio("filled"));
  expect(chart()).toMatchObject({ kind: "radar", radarFilled: true });
  expect(radio("filled").getAttribute("aria-checked")).toBe("true");
  // Each type is an icon named as in Excel, and the checked type's name shows under them.
  expect(radio("filled").getAttribute("aria-label")).toBe("Filled Radar");
  expect(host.querySelector(".sheetwrite-panel-kind-name")?.textContent).toBe("Filled Radar");
  press(radio(null));
  expect(chart()).not.toHaveProperty("radarFilled");
  for (const series of chart()?.series ?? []) expect(series).not.toHaveProperty("marker");
  expect(radio(null).getAttribute("aria-checked")).toBe("true");
  expect(radio("markers").getAttribute("aria-checked")).toBe("false");
});

// Excel 16.0.20625's Insert › Combo Chart presets give the second half of the series their
// own type, at a gap width of 150% and no overlap; Change Chart Type › Combo then sets each
// series's Chart Type and Secondary Axis.
it("makes a combo chart and sets each series's chart type and axis", async () => {
  const { grid, host, press } = await inserted_chart();
  const chart = () => grid.getCharts("s1")[0];
  const radio = (combo: string) => {
    const found = host.querySelector<HTMLElement>(`[role="radio"][data-combo="${combo}"]`);
    if (found === null) throw new Error(`no ${combo} type`);
    return found;
  };
  const secondary = radio("columnLineSecondary");
  press(secondary);
  expect(chart()).toMatchObject({ kind: "column", gapWidth: 150, overlap: 0 });
  expect(chart()?.series[0]).not.toHaveProperty("kind");
  expect(chart()?.series[1]).toMatchObject({ kind: "line", secondaryAxis: true });
  expect(secondary.getAttribute("aria-checked")).toBe("true");

  // A Chart Type and a Secondary Axis per series.
  const type_of = (index: number) => {
    const found = host.querySelector<HTMLSelectElement>(`[data-focus-key="combo-kind-${index}"]`);
    if (found === null) throw new Error("no series chart types");
    return found;
  };
  const second_axis = host.querySelector<HTMLInputElement>('[data-focus-key="combo-axis-1"]');
  expect(second_axis?.checked).toBe(true);
  expect(type_of(1).value).toBe("line");
  type_of(0).value = "area-stacked";
  type_of(0).dispatchEvent(new Event("change", { bubbles: true }));
  expect(chart()?.series[0]).toMatchObject({ kind: "area", grouping: "stacked" });
  type_of(1).value = "lineMarkers";
  type_of(1).dispatchEvent(new Event("change", { bubbles: true }));
  expect(chart()?.series[1]).toMatchObject({ kind: "line", marker: {}, secondaryAxis: true });
  expect(radio("custom").getAttribute("aria-checked")).toBe("true");
  const combo = radio("custom");

  // Clustered Column clears the series' own kinds and axes.
  press(
    host.querySelector<HTMLElement>(
      '[role="radio"][data-kind="column"]:not([data-grouping]):not([data-combo])',
    ) ?? combo,
  );
  for (const series of chart()?.series ?? []) {
    expect(series).not.toHaveProperty("kind");
    expect(series).not.toHaveProperty("secondaryAxis");
  }
});

it("validates series ranges as A1 text and shows the error inline", async () => {
  const { grid, chartOps: chart_ops, host, key } = await inserted_chart();
  chart_ops.length = 0;
  const values = host.querySelectorAll<HTMLInputElement>(".sheetwrite-panel-series input")[1];
  if (values === undefined) throw new Error("no series Values field");
  // The data is two rows by two columns: as in Excel, each row is a series.
  expect(values.value).toBe("B2:C2");

  values.focus();
  values.value = "B2:B";
  key(values, "Enter");
  expect(chart_ops).toHaveLength(0);
  expect(values.getAttribute("aria-invalid")).toBe("true");
  const error = host.querySelector(`#${values.getAttribute("aria-describedby")}`);
  expect(error?.textContent).toContain("Enter a cell or range");

  values.value = "Sheet1!B1:B3";
  key(values, "Enter");
  expect(chart_ops).toHaveLength(1);
  expect(values.hasAttribute("aria-invalid")).toBe(false);
  expect(grid.getCharts("s1")[0]?.series[0]?.values).toEqual(range(0, 1, 2, 1));

  // Undo comes from elsewhere: the field shows the restored range.
  values.blur();
  grid.undo();
  expect(values.value).toBe("B2:C2");
});

it("inserts nothing when the grid is destroyed while the panel chunk loads", async () => {
  const {
    grid,
    chartOps: chart_ops,
    control,
    openTab: open_tab,
    press,
    selectRange: select_range,
  } = await setup();
  open_tab("Insert");
  select_range(0, 0, 2, 2);

  press(control("Chart"));
  const loading = loadPanels(grid);
  grid.destroy();

  // The grid's abort reason: command runners treat it as cancellation.
  await expect(loading).rejects.toMatchObject({ name: "AbortError" });
  expect(chart_ops).toEqual([]);
});

it("keeps a draft on the first Escape and closes on the second", async () => {
  const { panel, field, key } = await inserted_chart();
  const title = field("Chart title");
  title.focus();
  title.value = "Draft";

  key(title, "Escape");
  expect(title.value).toBe("");
  expect(panel()).not.toBeNull();
  key(title, "Escape");
  expect(panel()).toBeNull();
});

it("resizes the panel from its handle within a range that follows the grid's width", async () => {
  // The grid hears of its host's new width from a ResizeObserver; keep the one watching the host.
  const resized: Array<() => void> = [];
  const native_observer = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class implements ResizeObserver {
    constructor(private readonly callback: ResizeObserverCallback) {}
    observe(target: Element): void {
      if (target.parentElement === document.body) resized.push(() => this.callback([], this));
    }
    unobserve(): void {}
    disconnect(): void {}
  };
  const { grid, host, size } = await setup().finally(() => {
    globalThis.ResizeObserver = native_observer;
  });
  // The panel renders and takes focus at its width: in a host still shrunk to
  // its content, the focus would scroll the panel's body.
  const widths_at_render: string[] = [];
  const notes = {
    title: "Notes",
    render: () => {
      widths_at_render.push(
        host.querySelector<HTMLElement>(".sheetwrite-panel-host")?.style.width ?? "",
      );
      return () => {};
    },
  };
  const handle = (): Element | null => host.querySelector('.sheetwrite-panel [role="separator"]');
  const width = () => [
    host.querySelector<HTMLElement>(".sheetwrite-panel-host")?.style.width,
    handle()?.getAttribute("aria-valuenow"),
  ];
  const press_on_handle = (name: string, shift_key = false): void => {
    const target = handle();
    if (target === null) throw new Error("no panel resize handle");
    target.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: name,
        shiftKey: shift_key,
        bubbles: true,
        cancelable: true,
      }),
    );
  };
  grid.openPanel(notes);
  expect(width()).toEqual(["320px", "320"]);
  expect(widths_at_render).toEqual(["320px"]);

  // The handle is on the panel's left edge: Left widens, Right narrows.
  press_on_handle("ArrowLeft");
  expect(width()).toEqual(["336px", "336"]);
  press_on_handle("ArrowRight", true);
  expect(width()).toEqual(["280px", "280"]);
  // The 900 px grid would keep 160 px of cells, but no panel is wider than 720 px.
  press_on_handle("End");
  press_on_handle("ArrowLeft");
  expect(width()).toEqual(["720px", "720"]);
  press_on_handle("Home");
  press_on_handle("ArrowRight");
  expect(width()).toEqual(["280px", "280"]);
  press_on_handle("ArrowLeft");

  grid.openPanel(null);
  grid.openPanel(notes);
  expect(width()).toEqual(["296px", "296"]);

  // Each panel keeps its own width for the session, whichever opened last.
  const query_steps = { title: "Query Steps", render: () => () => undefined };
  grid.openPanel(query_steps);
  expect(width()).toEqual(["320px", "320"]);
  press_on_handle("End");
  grid.openPanel(notes);
  expect(width()).toEqual(["296px", "296"]);
  grid.openPanel(query_steps);
  expect(width()).toEqual(["720px", "720"]);
  grid.openPanel(notes);

  // A 700 px grid keeps 160 px of cells: the handle's range follows it.
  size.width = 700;
  for (const notify of resized) notify();
  expect([...width(), handle()?.getAttribute("aria-valuemax")]).toEqual(["296px", "296", "540"]);
  // Below 600 px the panel covers the whole grid, and the handle hides.
  size.width = 500;
  for (const notify of resized) notify();
  expect([width()[0], handle()?.hasAttribute("hidden")]).toEqual(["100%", true]);
});

it("disables Insert › Chart without a selection and on a read-only grid", async () => {
  const { grid, control, openTab: open_tab, selectRange: select_range } = await setup();
  open_tab("Insert");
  grid.setSelection(null);
  expect(control("Chart").disabled).toBe(true);
  select_range(0, 0, 1, 1);
  expect(control("Chart").disabled).toBe(false);
  grid.setReadOnly(true);
  expect(control("Chart").disabled).toBe(true);
});

it("enables Insert › PivotTable over a selection on the engine's store", async () => {
  const { control, openTab: open_tab, selectRange: select_range } = await setup();
  open_tab("Insert");
  select_range(0, 0, 2, 2);

  expect(control("PivotTable").disabled).toBe(false);
});

it("explains the formula in the focus cell from metadata and follows the selection", async () => {
  const { grid, control, openTab: open_tab, panel, press } = await setup();
  const formula = "=ROUND(SUM(B2:C3), 1)+NOPE(B2)";
  grid.applyTransaction({
    patches: [
      {
        op: "set",
        addr: { sheet: "s1", row: 0, col: 3 },
        value: { kind: "formula", src: formula },
      },
    ],
  });
  grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 3 } });
  open_tab("Formulas");
  press(control("Explain Formula"));
  await loadPanels(grid);
  // The panel reads the function list on open; this awaits the same table load.
  await listFunctions(grid.store);
  await Promise.resolve();

  const text = panel()?.textContent ?? "";
  expect(text).toContain("Formula in D1");
  expect(text).toContain("ROUND(number, num_digits)");
  expect(text).toContain("num_digits: 1");
  expect(text).toContain("B2:C3: 4 cells on this sheet");
  expect(text).toContain("NOPE is not a known function. The cell shows #NAME?.");

  grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 1 } });
  expect(panel()?.textContent).toContain("Select a cell with a formula to explain it.");
});

it.each([
  ["loads panels only on first use", "./packages/core/test/panel-loading-probe.ts"],
  [
    "shows a failed ribbon load to the user and still reports it",
    "./packages/core/test/ribbon-fallback-probe.ts",
  ],
])("%s", async (_description, path) => {
  // Isolate module loading mocks.
  const probe = Bun.spawn([process.execPath, "--preload", "./test/test-setup.ts", path], {
    cwd: new URL("../../..", import.meta.url).pathname,
    stdout: "pipe",
    stderr: "pipe",
  });
  const [exit_code, stdout, stderr] = await Promise.all([
    probe.exited,
    new Response(probe.stdout).text(),
    new Response(probe.stderr).text(),
  ]);
  expect({ exitCode: exit_code, stdout, stderr }).toEqual({ exitCode: 0, stdout: "", stderr: "" });
});
