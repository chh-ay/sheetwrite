import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { pivotsAddon } from "../src/pivots.js";
import { registerQueryCommands } from "../src/query-commands.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type {
  DocumentOp,
  QueryCommands,
  SavedQuery,
  Workbook,
  WorkbookTable,
} from "../src/types.js";
import { eventually } from "./fixtures.js";

let restore: () => void;
const grids: GridImpl[] = [];

const RIBBON_MODULE = "../src/ribbon/ribbon.js";
const QUERY_PANEL_MODULE = "../src/panels/query-panel.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [pivotsAddon()] });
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

const table = (id: string, col: number, column_ids: [string, string]): WorkbookTable => ({
  id,
  name: id[0]?.toUpperCase() + id.slice(1),
  range: { sheet: "s1", start: { row: 0, col }, end: { row: 3, col: col + 1 } },
  columns: column_ids.map((column_id) => ({ id: column_id, name: column_id })),
  headerRow: true,
  totalsRow: false,
});

const orders: WorkbookTable = {
  id: "orders",
  name: "Orders",
  range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
  columns: [
    { id: "region", name: "Region" },
    { id: "amount", name: "Amount" },
  ],
  headerRow: true,
  totalsRow: false,
};

const sales: SavedQuery = {
  id: "sales",
  name: "Sales",
  source: {
    kind: "csv",
    sourceId: "sales-feed",
    columns: [
      { id: "region", name: "Region", type: "text" },
      { id: "total", name: "Total", type: "number" },
    ],
  },
  steps: [],
};

/** A session stand-in: core never loads the query engine, so it sees only this seam. */
class FakeCommands implements QueryCommands {
  readonly defined: SavedQuery[] = [];
  readonly refreshes: Array<{ ids: readonly string[] | null; signal: AbortSignal }> = [];
  private release: (() => void) | undefined;

  constructor(private readonly grid: GridImpl) {}

  define(query: SavedQuery): string | null {
    this.defined.push(query);
    const result = this.grid.applyTransaction({ patches: [{ op: "setQuery", query }] });
    return result.status === "applied" ? null : "rejected";
  }

  refresh(ids: readonly string[] | null, signal: AbortSignal): Promise<string | null> {
    this.refreshes.push({ ids, signal });
    const { promise, resolve } = Promise.withResolvers<string | null>();
    this.release = () => resolve(null);
    signal.addEventListener("abort", () => resolve("aborted by the session"));
    return promise;
  }

  finish(): void {
    this.release?.();
  }
}

async function setup(xlsx_source?: Workbook["xlsxSource"], data_model?: Workbook["dataModel"]) {
  const columns = ["a", "b", "c", "d", "e"].map((key) => ({
    key,
    header: key.toUpperCase(),
    type: "text" as const,
    width: 100,
  }));
  const workbook: Workbook = {
    ...(xlsx_source === undefined ? {} : { xlsxSource: xlsx_source }),
    ...(data_model === undefined ? {} : { dataModel: data_model }),
    activeSheet: "s1",
    sheets: [{ id: "s1", name: "Sheet1", rowCount: 20, columns }],
  };
  const store = new SheetwriteStore(workbook);
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 1400 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);
  const grid = new GridImpl(host, { workbook, readOnly: false, config: { ribbon: true } }, store);
  grids.push(grid);
  // Await the ribbon's lazy mount, which loads its own chunk.
  await import(RIBBON_MODULE);

  const scope = ".sheetwrite-ribbon-panel:not([hidden])";
  /** A shown ribbon command; renderers keep unavailable commands as hidden elements. */
  const control = (label: string): HTMLButtonElement | null => {
    const element = host.querySelector<HTMLButtonElement>(`${scope} [aria-label="${label}"]`);
    return element === null || element.closest("[hidden]") !== null ? null : element;
  };
  const open_tab = (name: string): void => {
    const tab = [...host.querySelectorAll<HTMLElement>('[role="tab"]')].find(
      (candidate) => candidate.textContent === name,
    );
    if (tab === undefined) throw new Error(`no ribbon tab "${name}"`);
    tab.click();
  };
  const field = (label: string, index = 0): HTMLButtonElement => {
    const labels = [...host.querySelectorAll<HTMLElement>(".sheetwrite-panel-field")].filter(
      (candidate) => candidate.querySelector(".sheetwrite-panel-label")?.textContent === label,
    );
    const select = labels[index]?.querySelector<HTMLButtonElement>("[role=combobox]");
    if (select == null) throw new Error(`no panel field "${label}"`);
    return select;
  };
  const press = (target: Element) =>
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  const choose = (select: HTMLButtonElement, value: string) => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const add_table = (definition: WorkbookTable) => {
    const patch: DocumentOp = { op: "addTable", table: definition };
    expect(grid.applyTransaction({ patches: [patch] }).status).toBe("applied");
  };

  const panel_shown = () =>
    eventually(
      () => host.querySelector(".sheetwrite-panel-skeleton") === null,
      "the panel's code loads",
    );

  /** Runs a Data command, or the entry `item` of its menu. */
  const open_panel = async (command: string, item?: string) => {
    open_tab("Data");
    const button = control(item === undefined ? command : `${command} options`);
    if (button === null) throw new Error(`missing ${command} command`);
    press(button);
    if (item !== undefined) {
      const entry = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
        (candidate) => candidate.textContent?.includes(item),
      );
      if (entry === undefined) throw new Error(`no ${item} in the ${command} menu`);
      press(entry);
    }
    await loadPanels(grid);
    await panel_shown();
  };
  const input = <T extends HTMLElement = HTMLInputElement>(focus_key: string): T => {
    const element = host.querySelector<T>(`[data-focus-key="${focus_key}"]`);
    if (element === null) throw new Error(`no panel control "${focus_key}"`);
    return element;
  };
  const submit = () =>
    host
      .querySelector("form")
      ?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  /** A Data command's button while the ribbon shows it. */
  const command_button = (id: string): HTMLButtonElement => {
    const button = host.querySelector<HTMLButtonElement>(
      `.sheetwrite-ribbon [data-command="${id}"]`,
    );
    for (let node: HTMLElement | null = button; node !== null; node = node.parentElement) {
      if (node.hidden) throw new Error(`command ${id} is hidden`);
    }
    if (button === null) throw new Error(`no command ${id}`);
    return button;
  };
  const open_query_panel = async (id: string): Promise<void> => {
    open_tab("Data");
    press(command_button(id));
    await loadPanels(grid);
    await import(QUERY_PANEL_MODULE);
    await panel_shown();
  };
  const button_labelled = (label: string): HTMLButtonElement => {
    const found = [...host.querySelectorAll<HTMLButtonElement>(".sheetwrite-panel button")].find(
      (candidate) => candidate.textContent === label && !candidate.hidden,
    );
    if (found === undefined) throw new Error(`no panel button ${label}`);
    return found;
  };
  return {
    grid,
    host,
    field,
    press,
    choose,
    addTable: add_table,
    openPanel: open_panel,
    input,
    submit,
    openTab: open_tab,
    commandButton: command_button,
    openQueryPanel: open_query_panel,
    buttonLabelled: button_labelled,
  };
}

it("creates, edits and deletes a relationship as single undo steps", async () => {
  const {
    grid,
    host,
    field,
    press,
    choose,
    input,
    addTable: add_table,
    openPanel: open_panel,
  } = await setup();
  add_table(table("orders", 0, ["customer", "amount"]));
  add_table(table("customers", 3, ["id", "region"]));
  await open_panel("Relationships");

  expect(host.querySelector(".sheetwrite-panel")?.textContent).toContain("2 columns · 3 rows");
  choose(field("Data table"), "orders");
  choose(field("Key column", 0), "customer");
  choose(field("Lookup table"), "customers");
  choose(field("Key column", 1), "id");
  const save = host.querySelector<HTMLButtonElement>('[data-focus-key="save-relationship"]');
  if (save === null) throw new Error("missing save button");
  press(save);

  const created = {
    id: "relationship-1",
    from: { table: "orders", column: "customer" },
    to: { table: "customers", column: "id" },
  };
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([created]);
  // The engine checks the keys at once.
  expect(host.querySelector(".sheetwrite-panel")?.textContent).toContain("Every key matches.");

  const label = "Orders[customer] → Customers[id]";
  const edit = host.querySelector<HTMLButtonElement>(`[aria-label="Edit ${label}"]`);
  if (edit === null) throw new Error("missing edit button");
  press(edit);
  choose(field("Key column", 0), "amount");
  press(save);
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([
    { ...created, from: { table: "orders", column: "amount" } },
  ]);
  grid.undo();
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([created]);

  // Unticking Active keeps the relationship for USERELATIONSHIP only.
  const edit_again = host.querySelector<HTMLButtonElement>(`[aria-label="Edit ${label}"]`);
  if (edit_again === null) throw new Error("missing edit button");
  press(edit_again);
  press(input("relationship-active"));
  press(save);
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([
    { ...created, active: false },
  ]);
  expect(host.querySelector(".sheetwrite-panel")?.textContent).toContain(
    "Inactive · Every key matches.",
  );
  grid.undo();
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([created]);

  const remove = host.querySelector<HTMLButtonElement>(`[aria-label="Delete ${label}"]`);
  if (remove === null) throw new Error("missing delete button");
  press(remove);
  expect(grid.store.getWorkbook().dataModel).toBeUndefined();
  grid.undo();
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([created]);
  grid.undo();
  expect(grid.store.getWorkbook().dataModel).toBeUndefined();
});

it("lists a table only Excel's model holds as read-only with its rows, relates it, and marks it a date table only by a date column", async () => {
  const stored = {
    id: "excel-model:Sales_1",
    name: "Sales",
    rows: 6,
    columns: [
      { id: "Region", name: "Region", type: "text" as const },
      { id: "Day", name: "Day", type: "date" as const },
    ],
    source: { table: "Sales_1" },
  };
  const {
    grid,
    host,
    field,
    press,
    choose,
    submit,
    addTable: add_table,
    openPanel: open_panel,
  } = await setup(undefined, { relationships: [], storedTables: [stored] });
  add_table(table("regions", 3, ["region", "manager"]));
  await open_panel("Relationships");

  const panel = () => host.querySelector(".sheetwrite-panel")?.textContent ?? "";
  const sales_row = [...host.querySelectorAll(".sheetwrite-list-row")].find(
    (row) => row.querySelector(".sheetwrite-list-name")?.textContent === "Sales",
  );
  const detail = sales_row?.querySelector(".sheetwrite-list-detail")?.textContent ?? "";
  expect(detail).toMatch(/read-only/iu);
  expect(detail).toMatch(/\b6\b/u);
  choose(field("Data table"), stored.id);
  choose(field("Key column"), "Region");
  choose(field("Lookup table"), "regions");
  choose(field("Key column", 1), "region");
  submit();
  expect(grid.store.getWorkbook().dataModel?.relationships).toEqual([
    {
      id: "relationship-1",
      from: { table: stored.id, column: "Region" },
      to: { table: "regions", column: "region" },
    },
  ]);

  const pick = host.querySelector<HTMLButtonElement>('[aria-label="Date table settings of Sales"]');
  if (pick === null) throw new Error("missing date table settings");
  press(pick);
  const save = () => {
    const button = host.querySelector<HTMLButtonElement>('[data-focus-key="save-date-table"]');
    if (button === null) throw new Error("missing date table save button");
    press(button);
  };
  // Excel's model types the column: a text column is no date column.
  choose(field("Date column"), "Region");
  save();
  expect(grid.store.getWorkbook().dataModel?.dateTables).toBeUndefined();
  expect(panel()).toContain("The date column must hold dates.");
  choose(field("Date column"), "Day");
  save();
  expect(grid.store.getWorkbook().dataModel?.dateTables).toEqual([
    { table: stored.id, column: "Day" },
  ]);
});

it("marks a table as a date table by a column of dates and removes the mark, each as one undo step", async () => {
  const {
    grid,
    host,
    field,
    press,
    choose,
    addTable: add_table,
    openPanel: open_panel,
  } = await setup();
  add_table(table("orders", 0, ["customer", "amount"]));
  add_table(table("customers", 3, ["id", "region"]));
  await open_panel("Relationships");

  const pick = host.querySelector<HTMLButtonElement>(
    '[aria-label="Date table settings of Customers"]',
  );
  if (pick === null) throw new Error("missing date table settings");
  press(pick);
  choose(field("Date column"), "id");
  const save = host.querySelector<HTMLButtonElement>('[data-focus-key="save-date-table"]');
  if (save === null) throw new Error("missing date table save button");
  // As Excel's Mark as Date Table, the panel refuses a column that is not dates.
  press(save);
  expect(grid.store.getWorkbook().dataModel).toBeUndefined();
  expect(host.querySelector(".sheetwrite-panel")?.textContent).toContain(
    "The date column must hold dates.",
  );

  const dates = [46_023, 46_024, 46_025].map((day, index): DocumentOp => ({
    op: "set",
    addr: { sheet: "s1", row: index + 1, col: 3 },
    value: { kind: "literal", value: day },
    style: { numberFormat: "yyyy-mm-dd" },
  }));
  expect(grid.applyTransaction({ patches: dates }).status).toBe("applied");
  press(save);
  const marked = { table: "customers", column: "id" };
  expect(grid.store.getWorkbook().dataModel?.dateTables).toEqual([marked]);
  expect(host.querySelector(".sheetwrite-panel")?.textContent).toContain("Date table by id");

  press(pick);
  choose(field("Date column"), "");
  const save_again = host.querySelector<HTMLButtonElement>('[data-focus-key="save-date-table"]');
  if (save_again === null) throw new Error("missing date table save button");
  press(save_again);
  expect(grid.store.getWorkbook().dataModel).toBeUndefined();
  grid.undo();
  expect(grid.store.getWorkbook().dataModel?.dateTables).toEqual([marked]);
  grid.undo();
  expect(grid.store.getWorkbook().dataModel).toBeUndefined();
});

it("creates, renames and removes a measure from Data › Measures, each as one undo step", async () => {
  const { grid, input, press, submit, addTable: add_table, openPanel: open_panel } = await setup();
  add_table(orders);
  await open_panel("Measures");
  const measures = () => grid.store.getWorkbook().dataModel?.measures ?? [];

  input("measure-name").value = "Total";
  input("measure-formula").value = "SUM(Orders[Amount])";
  submit();
  expect(measures()).toEqual([
    { id: "measure-1", name: "Total", table: "orders", formula: "=SUM(Orders[Amount])" },
  ]);

  press(input("new-measure"));
  input("measure-name").value = "Double";
  input("measure-formula").value = "=[Total]*2";
  submit();
  expect(measures().map((measure) => measure.id)).toEqual(["measure-1", "measure-2"]);

  // Editing the first measure renames it, and the reference to it follows.
  press(input("edit-measure-1"));
  expect(input("measure-name").value).toBe("Total");
  input("measure-name").value = "Revenue";
  submit();
  expect(measures().map((measure) => [measure.name, measure.formula])).toEqual([
    ["Revenue", "=SUM(Orders[Amount])"],
    ["Double", "=[Revenue]*2"],
  ]);

  press(input("remove-measure-2"));
  expect(measures().map((measure) => measure.name)).toEqual(["Revenue"]);
  grid.undo();
  expect(measures().map((measure) => measure.name)).toEqual(["Revenue", "Double"]);
  grid.undo();
  expect(measures().map((measure) => [measure.name, measure.formula])).toEqual([
    ["Total", "=SUM(Orders[Amount])"],
    ["Double", "=[Total]*2"],
  ]);
});

it("creates, renames and removes a calculated column from the Data › Measures menu", async () => {
  const { grid, input, press, submit, addTable: add_table, openPanel: open_panel } = await setup();
  add_table(orders);
  await open_panel("Measures", "Calculated Columns");
  const columns = () => grid.store.getWorkbook().dataModel?.calculatedColumns ?? [];

  input("calculated-column-name").value = "Net";
  input("calculated-column-formula").value = "[Amount] * 0.9";
  submit();
  expect(columns()).toEqual([
    { id: "calculated-column-1", name: "Net", table: "orders", formula: "=[Amount] * 0.9" },
  ]);

  press(input("new-calculated-column"));
  input("calculated-column-name").value = "Doubled";
  input("calculated-column-formula").value = "=[Net] * 2";
  submit();

  // Renaming a column renames the bare references of its table's other columns.
  press(input("edit-calculated-column-1"));
  input("calculated-column-name").value = "Margin";
  submit();
  expect(columns().map((column) => [column.name, column.formula])).toEqual([
    ["Margin", "=[Amount] * 0.9"],
    ["Doubled", "=[Margin] * 2"],
  ]);

  press(input("remove-calculated-column-2"));
  expect(columns().map((column) => column.name)).toEqual(["Margin"]);
  grid.undo();
  expect(columns().map((column) => column.name)).toEqual(["Margin", "Doubled"]);
});

it("creates, reorders and removes a hierarchy from the Data › Measures menu, and PivotTable Fields adds its levels", async () => {
  const {
    grid,
    host,
    input,
    press,
    submit,
    addTable: add_table,
    openPanel: open_panel,
  } = await setup();
  const cells: DocumentOp[] = [
    ["Region", "Amount"],
    ["East", 10],
    ["West", 20],
    ["East", 5],
  ].flatMap((row, r) =>
    row.map((value, col): DocumentOp => ({
      op: "set",
      addr: { sheet: "s1", row: r, col },
      value: { kind: "literal", value },
    })),
  );
  expect(grid.applyTransaction({ patches: cells }).status).toBe("applied");
  add_table(orders);
  await open_panel("Measures", "Hierarchies");
  const hierarchies = () => grid.store.getWorkbook().dataModel?.hierarchies ?? [];

  // Without a level, the form keeps its values and says what is missing.
  input("hierarchy-name").value = "Drill";
  submit();
  expect(hierarchies()).toEqual([]);
  expect(host.textContent).toContain("Enter a name and add at least one level.");

  // Region, then Amount; Up moves Amount above Region.
  press(input("add-hierarchy-level"));
  press(input("add-hierarchy-level"));
  press(input("level-amount-up"));
  submit();
  expect(hierarchies()).toEqual([
    { id: "hierarchy-1", name: "Drill", table: "orders", levels: ["amount", "region"] },
  ]);

  // A column's name is taken.
  press(input("new-hierarchy"));
  input("hierarchy-name").value = "region";
  press(input("add-hierarchy-level"));
  submit();
  expect(hierarchies().length).toBe(1);
  expect(host.textContent).toContain("A column or a hierarchy of this table has this name.");

  const pivot = {
    id: "by-region",
    name: "PivotTable1",
    source: { table: "orders" },
    anchor: { row: 6, col: 0 },
    rows: [],
    columns: [],
    values: [{ field: 1, aggregation: "SUM" as const }],
  };
  expect(grid.setPivot(pivot, "s1").status).toBe("applied");
  (await loadPanels(grid)).openPivotPanel(grid, "s1", "by-region");
  const box = () => {
    const found = host.querySelector<HTMLInputElement>(
      '[data-focus-key="hierarchy-hierarchy-1-box"]',
    );
    if (found === null) throw new Error("PivotTable Fields does not list the hierarchy");
    return found;
  };
  expect(box().checked).toBe(false);
  box().checked = true;
  box().dispatchEvent(new Event("change", { bubbles: true }));
  const saved = () => grid.store.getWorkbook().sheets[0]?.pivots?.[0];
  // Its levels go to Rows, outermost first, and it shows ticked.
  expect(saved()?.rows).toEqual([1, 0]);
  expect(box().checked).toBe(true);
  // Amount stays a value field too, as a ticked field does.
  expect(saved()?.values).toEqual([{ field: 1, aggregation: "SUM" }]);
  // Unticking takes the levels out of every area, as unticking a field does.
  box().checked = false;
  box().dispatchEvent(new Event("change", { bubbles: true }));
  expect(saved()?.rows).toEqual([]);
  expect(saved()?.values).toEqual([]);

  await open_panel("Measures", "Hierarchies");
  press(input("remove-hierarchy-1"));
  expect(hierarchies()).toEqual([]);
  grid.undo();
  expect(hierarchies().length).toBe(1);
});

it("lists the base table's calculated columns in PivotTable Fields and adds one to Rows", async () => {
  const { grid, host, addTable: add_table } = await setup();
  const cells: DocumentOp[] = [
    ["Region", "Amount"],
    ["East", 10],
    ["West", 20],
    ["East", 5],
  ].flatMap((row, r) =>
    row.map((value, col): DocumentOp => ({
      op: "set",
      addr: { sheet: "s1", row: r, col },
      value: { kind: "literal", value },
    })),
  );
  expect(grid.applyTransaction({ patches: cells }).status).toBe("applied");
  add_table(orders);
  const net = {
    id: "net",
    name: "Size",
    table: "orders",
    formula: '=IF([Amount] > 8, "big", "small")',
  };
  expect(
    grid.applyTransaction({ patches: [{ op: "setCalculatedColumn", column: net }] }).status,
  ).toBe("applied");
  const pivot = {
    id: "by-region",
    name: "PivotTable1",
    source: { table: "orders" },
    anchor: { row: 6, col: 0 },
    rows: [0],
    columns: [],
    values: [{ field: 1, aggregation: "SUM" as const }],
  };
  expect(grid.setPivot(pivot, "s1").status).toBe("applied");
  (await loadPanels(grid)).openPivotPanel(grid, "s1", "by-region");

  const section = [...host.querySelectorAll<HTMLElement>(".sheetwrite-panel-section")].find(
    (candidate) => candidate.textContent?.startsWith("Calculated columns: Orders"),
  );
  const box = section?.querySelector<HTMLInputElement>('[data-focus-key="related-orders-net-box"]');
  if (box == null) throw new Error("the field list does not list Orders[Size]");
  box.checked = true;
  box.dispatchEvent(new Event("change", { bubbles: true }));
  const saved = grid.store.getWorkbook().sheets[0]?.pivots?.[0];
  expect(saved?.source).toEqual({
    model: {
      table: "orders",
      fields: [
        { table: "orders", column: "region" },
        { table: "orders", column: "amount" },
        { table: "orders", column: "net" },
      ],
    },
  });
  // A text field goes to Rows, after Region.
  expect(saved?.rows).toEqual([0, 2]);
});

it("keeps the form and names a taken name the model would refuse", async () => {
  const { grid, host, input, submit, addTable: add_table, openPanel: open_panel } = await setup();
  add_table(orders);
  await open_panel("Measures");

  // A measure name may not repeat a column name of its home table.
  input("measure-name").value = "Amount";
  input("measure-formula").value = "=SUM(Orders[Amount])";
  submit();
  expect(grid.store.getWorkbook().dataModel?.measures ?? []).toEqual([]);
  expect(input("measure-name").value).toBe("Amount");
  expect(input("measure-name").getAttribute("aria-invalid")).toBe("true");
  expect(host.textContent).toContain(
    "A column of this table, a measure or a calculated column has this name.",
  );

  // Nor may a calculated column's: Total is a measure now.
  input("measure-name").value = "Total";
  submit();
  await open_panel("Measures", "Calculated Columns");
  input("calculated-column-name").value = "total";
  input("calculated-column-formula").value = "=[Amount] * 2";
  submit();
  expect(grid.store.getWorkbook().dataModel?.calculatedColumns ?? []).toEqual([]);
  expect(input("calculated-column-name").getAttribute("aria-invalid")).toBe("true");
});

it("runs one Refresh All, and a second press cancels it", async () => {
  const { grid, host, commandButton: command_button, openTab: open_tab, press } = await setup();
  const commands = new FakeCommands(grid);
  registerQueryCommands(grid, commands);
  open_tab("Data");
  const refresh_all = command_button("refreshAll");

  press(refresh_all);
  expect(commands.refreshes).toHaveLength(1);
  expect(commands.refreshes[0]?.ids).toBeNull();
  // A user's second click is a later task; the first press's busy state has ended.
  await Promise.resolve();

  press(refresh_all);
  expect(commands.refreshes).toHaveLength(1);
  expect(commands.refreshes[0]?.signal.aborted).toBe(true);
  await Promise.resolve();
  await Promise.resolve();
  expect(host.textContent).toContain("The refresh was cancelled; nothing was written.");
});

it("saves a new query from Get Data through the session's define", async () => {
  const { grid, press, openQueryPanel: open_query_panel, input } = await setup();
  const commands = new FakeCommands(grid);
  registerQueryCommands(grid, commands);
  await open_query_panel("getData");

  input<HTMLInputElement>("query-name").value = "Sales";
  input<HTMLInputElement>("query-source-id").value = "sales-feed";
  input<HTMLInputElement>("query-locator").value = "https://example.test/sales.csv";
  input<HTMLTextAreaElement>("query-columns").value = "Region: text\nTotal: number";
  press(input("query-add-step"));
  const step = document.querySelector<HTMLInputElement>(
    '[aria-label="Steps"] input[aria-label="Step"]',
  );
  if (step === null) throw new Error("no step input");
  step.value = "Total >= 100";
  input<HTMLInputElement>("query-table-name").value = "SalesTable";
  input<HTMLInputElement>("query-anchor").value = "B2";
  input<HTMLButtonElement>("query-save").click();

  expect(commands.defined).toEqual([
    {
      id: "sales",
      name: "Sales",
      source: {
        kind: "csv",
        sourceId: "sales-feed",
        columns: sales.source.columns,
        locator: "https://example.test/sales.csv",
      },
      steps: [
        {
          kind: "filter",
          predicate: { kind: "compare", column: "total", op: "gte", value: 100 },
        },
      ],
      output: {
        table: "query-sales",
        tableName: "SalesTable",
        anchor: { sheet: "s1", row: 1, col: 1 },
      },
    },
  ]);
  expect(grid.store.getWorkbook().queries?.map((query) => query.id)).toEqual(["sales"]);
});

it("lists saved queries, removes one undoably and shows kept unsupported members read-only", async () => {
  const {
    grid,
    host,
    press,
    openQueryPanel: open_query_panel,
    buttonLabelled: button_labelled,
  } = await setup({
    parts: [
      {
        name: "customXml/item1.xml",
        contentType: "application/xml",
        method: 0,
        crc32: 0,
        uncompressedSize: 0,
        data: "",
      },
    ],
    graphs: [
      {
        owner: "workbook",
        type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml",
        target: "customXml/item1.xml",
        queries: "0123456789abcdef",
        unsupportedQueries: [{ member: "Budget", reason: "schema" }],
        parts: ["customXml/item1.xml"],
        dependencies: [],
      },
    ],
  });
  expect(grid.applyTransaction({ patches: [{ op: "setQuery", query: sales }] }).status).toBe(
    "applied",
  );
  registerQueryCommands(grid, new FakeCommands(grid));
  await open_query_panel("queries");

  expect(host.querySelector(".sheetwrite-panel")?.textContent).toContain("Sales");
  const kept = host.querySelector('.sheetwrite-panel-card[aria-disabled="true"]');
  expect(kept?.textContent).toContain("Budget");
  expect(kept?.textContent).toContain("Not supported: schema.");
  expect(kept?.textContent).toContain("It stays in the file as it is");

  press(button_labelled("Remove"));
  expect(grid.store.getWorkbook().queries ?? []).toEqual([]);
  grid.undo();
  expect(grid.store.getWorkbook().queries).toEqual([sales]);
  grid.undo();
  expect(grid.store.getWorkbook().queries ?? []).toEqual([]);
});
