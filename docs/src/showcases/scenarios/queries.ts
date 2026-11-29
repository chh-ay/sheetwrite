import {
  colToA1,
  formatNumber,
  type CellScalar,
  type DocumentOp,
  type Grid,
  type Range,
  type SavedQuery,
  type Workbook,
} from "@sheetwrite/core";
import {
  queriesAddon,
  querySessionOf,
  type QueryRefreshResult,
  type QuerySession,
} from "@sheetwrite/queries";

import { fitColumnsToHost, flashCells, openAtTopLeft } from "../lib/grid-view.js";
import type { LiveScenario } from "./live-scenario.js";
import {
  createListeners,
  mountShowcaseShell,
  pressRibbonCommand,
  requireApplied,
} from "./showcase-shell.js";

// The queries showcase: the host serves an order feed (CSV) and a region list
// (JSON) from memory. Two saved queries shape them into workbook tables, and
// formulas on the Report sheet read the refreshed table. Queries &
// Connections stays open beside the grid: the reader edits a query's steps
// there, and new orders reach the workbook only through a refresh.

export const REPORT_SHEET = "report";
export const LARGE_SHEET = "large";
const ORDERS_SOURCE = "orders-feed";
const REGIONS_SOURCE = "regions";
const REGION_TOTALS_ID = "region-totals";
/** The query the steps open in the editor. */
export const REGION_TOTALS_NAME = "Region totals";

/** Orders in the feed when the page opens, and how many each "new orders" press adds. */
export const FEED_START_ROWS = 2_000;
export const FEED_BATCH_ROWS = 250;
/** Orders at or above this amount go to the Large orders table. */
export const LARGE_ORDER_AMOUNT = 1_500;

const REGIONS = [
  { code: "AM", regionName: "Americas", manager: "Ana Ruiz" },
  { code: "AP", regionName: "APAC", manager: "Chen Wei" },
  { code: "EU", regionName: "EMEA", manager: "Eli Moreau" },
  { code: "LA", regionName: "LATAM", manager: "Dana Holt" },
] as const;
/** Region codes weighted so the regions carry different order volumes. */
const FEED_REGION_WEIGHTS = ["AM", "AM", "AM", "EU", "EU", "AP", "LA"] as const;
const STATUSES = ["Shipped", "Shipped", "Shipped", "Packing", "Cancelled"] as const;
const MONEY = "$#,##0";
const COUNT = "#,##0";

/** One order line of the host's CSV feed; the index makes it deterministic. */
function feed_line(index: number): string {
  const region = FEED_REGION_WEIGHTS[(index * 5) % FEED_REGION_WEIGHTS.length] ?? "EU";
  const status = STATUSES[(index * 3) % STATUSES.length] ?? "Shipped";
  const amount = 40 + ((index * 389) % 2_160);
  const day = 1 + (index % 28);
  return `ORD-${10_001 + index},2026-10-${String(day).padStart(2, "0")},${region},${status},${amount}`;
}

const ORDER_FEED: SavedQuery["source"] = {
  kind: "csv",
  sourceId: ORDERS_SOURCE,
  columns: [
    { id: "order", name: "Order", type: "text" },
    { id: "date", name: "Date", type: "text" },
    { id: "region", name: "Region", type: "text" },
    { id: "status", name: "Status", type: "text" },
    { id: "amount", name: "Amount", type: "number" },
  ],
};

const REGION_TOTALS_QUERY: SavedQuery = {
  id: REGION_TOTALS_ID,
  name: REGION_TOTALS_NAME,
  source: ORDER_FEED,
  steps: [
    {
      kind: "filter",
      predicate: { kind: "compare", column: "status", op: "eq", value: "Shipped" },
    },
    { kind: "join", input: "regions", keys: [["region", "code"]], join: "left" },
    {
      kind: "group",
      keys: ["regionName"],
      aggregates: [
        { id: "revenue", name: "Revenue", op: "sum", column: "amount" },
        { id: "orders", name: "Orders", op: "countRows" },
      ],
    },
    // The region list's name column becomes the table's Region column.
    { kind: "rename", columns: [["regionName", "Region"]] },
  ],
  output: {
    table: REGION_TOTALS_ID,
    tableName: "RegionTotals",
    anchor: { sheet: REPORT_SHEET, row: 0, col: 0 },
  },
};

const REGIONS_QUERY: SavedQuery = {
  id: "regions",
  name: "Regions",
  source: {
    kind: "json",
    sourceId: REGIONS_SOURCE,
    columns: [
      { id: "code", name: "code", type: "text" },
      { id: "regionName", name: "regionName", type: "text" },
      { id: "manager", name: "manager", type: "text" },
    ],
  },
  steps: [],
};

const LARGE_ORDERS_QUERY: SavedQuery = {
  id: "large-orders",
  name: "Large orders",
  source: ORDER_FEED,
  steps: [
    {
      kind: "filter",
      predicate: { kind: "compare", column: "amount", op: "gte", value: LARGE_ORDER_AMOUNT },
    },
    { kind: "select", columns: ["order", "date", "region", "amount"] },
  ],
  output: {
    table: "large-orders",
    tableName: "LargeOrders",
    anchor: { sheet: LARGE_SHEET, row: 0, col: 0 },
  },
};

const SAVED_QUERIES = [REGIONS_QUERY, REGION_TOTALS_QUERY, LARGE_ORDERS_QUERY];
export const SAVED_QUERY_COUNT = SAVED_QUERIES.length;

/** Report formulas beside the Region totals table: they read it by its structured name. */
const REPORT_FORMULAS = [
  { label: "Total revenue", src: "=SUM(RegionTotals[Revenue])", format: MONEY },
  { label: "Orders counted", src: "=SUM(RegionTotals[Orders])", format: COUNT },
  { label: "Large orders", src: "=ROWS(LargeOrders[Order])", format: COUNT },
] as const;
type ReportFormulaLabel = (typeof REPORT_FORMULAS)[number]["label"];
const FORMULA_LABEL_COL = 4;
/** The Report sheet's used block: the Region totals table (a header and each region) and the formulas. */
const REPORT_ROWS_USED = Math.max(1 + REGIONS.length, REPORT_FORMULAS.length);
const REPORT_COLS_USED = FORMULA_LABEL_COL + 2;

/** Money columns: Revenue in Region totals and Amount in Large orders. */
const MONEY_COLUMNS: Readonly<Record<string, number>> = { [REPORT_SHEET]: 1, [LARGE_SHEET]: 3 };
const REPORT_ROW_COUNT = 24;
const LARGE_ROW_COUNT = 400;
/** The width of the grid's side panel, which Queries & Connections opens in. */
const SIDE_PANEL_WIDTH = 320;
/** Room for the side panel and the Region totals table beside it. */
const PANEL_BESIDE_GRID_MIN_WIDTH = 720;

function queries_workbook(host_width: number): Workbook {
  // A column format, because a refresh rewrites the table cells and their styles.
  const columns = (sheet: string, widths: readonly number[], row_count: number) => {
    const fitted = widths.map((width, index) => ({
      key: `c${index}`,
      header: colToA1(index),
      width,
      type: "text" as const,
      ...(MONEY_COLUMNS[sheet] === index ? { numberFormat: MONEY } : {}),
    }));
    fitColumnsToHost(fitted, host_width, row_count);
    return fitted;
  };
  return {
    activeSheet: REPORT_SHEET,
    sheets: [
      {
        id: REPORT_SHEET,
        name: "Report",
        rowCount: REPORT_ROW_COUNT,
        columns: columns(REPORT_SHEET, [96, 96, 72, 24, 128, 104], REPORT_ROW_COUNT),
      },
      {
        id: LARGE_SHEET,
        name: "Large orders",
        rowCount: LARGE_ROW_COUNT,
        columns: columns(LARGE_SHEET, [104, 104, 72, 96], LARGE_ROW_COUNT),
      },
    ],
    queries: SAVED_QUERIES,
  };
}

function report_operations(): DocumentOp[] {
  return REPORT_FORMULAS.flatMap((formula, row): DocumentOp[] => [
    {
      op: "set",
      addr: { sheet: REPORT_SHEET, row, col: FORMULA_LABEL_COL },
      value: { kind: "literal", value: formula.label },
    },
    {
      op: "set",
      addr: { sheet: REPORT_SHEET, row, col: FORMULA_LABEL_COL + 1 },
      value: { kind: "formula", src: formula.src },
    },
    {
      op: "setRangeStyle",
      range: {
        sheet: REPORT_SHEET,
        start: { row, col: FORMULA_LABEL_COL + 1 },
        end: { row, col: FORMULA_LABEL_COL + 1 },
      },
      style: { numberFormat: formula.format },
    },
  ]);
}

/** Why a refresh wrote nothing, with the engine's diagnostic when it has one. */
function refresh_failure(result: QueryRefreshResult): string {
  if (result.status === "failed") {
    const { code, step, column } = result.diagnostic;
    const at = [step === null ? null : `step ${step + 1}`, column].filter(Boolean).join(", ");
    return `${result.queryId} failed: ${code}${at ? ` (${at})` : ""}`;
  }
  if (result.status === "blocked") return `${result.queryId} is blocked: ${result.reason}`;
  return `Refresh All wrote nothing: ${result.status}`;
}

/** Whether a Region totals definition keeps only shipped orders. */
function keeps_shipped_only(query: SavedQuery | undefined): boolean {
  return (
    query?.steps.some(
      (step) =>
        step.kind === "filter" &&
        step.predicate.kind === "compare" &&
        step.predicate.column === "status",
    ) ?? false
  );
}

/** Poll until `find` returns an element, so a lazily loaded panel can be driven. */
async function element_appearing<T>(find: () => T | null, what: string): Promise<T> {
  const PANEL_TIMEOUT_MS = 5_000;
  const POLL_MS = 50;
  const deadline = performance.now() + PANEL_TIMEOUT_MS;
  for (;;) {
    const found = find();
    if (found !== null) return found;
    if (performance.now() > deadline) throw new Error(`${what} did not open`);
    const { promise, resolve } = Promise.withResolvers<void>();
    setTimeout(resolve, POLL_MS);
    await promise;
  }
}

/** A Report formula's value before and after a refresh. */
export interface FormulaChange {
  readonly label: ReportFormulaLabel;
  readonly before: string;
  readonly after: string;
}

export interface RefreshReading {
  readonly status: QueryRefreshResult["status"];
  readonly milliseconds: number;
}

export interface QueriesSnapshot {
  readonly feedRows: number;
  /** Source loads the host served, so a reader can see that undo fetches nothing. */
  readonly fetches: number;
  /** Whether Region totals' saved steps keep only shipped orders. */
  readonly shippedOnly: boolean;
  /** The query open in the panel's editor; null while none is. */
  readonly editing: string | null;
  /** Whether a definition changed after the last refresh, so the tables are older. */
  readonly definitionChanged: boolean;
  /** Whether orders arrived after the last refresh, so the tables are older than the feed. */
  readonly feedChanged: boolean;
  readonly lastRefresh: RefreshReading | null;
  /** What the last Refresh All changed, and what the last new orders changed. */
  readonly refreshChange: FormulaChange | null;
  readonly ordersChange: FormulaChange | null;
  readonly formulas: readonly { label: ReportFormulaLabel; src: string; value: string }[];
  readonly refreshing: boolean;
}

export interface QueriesScenario extends LiveScenario<QueriesSnapshot> {
  /** Open Region totals in the Queries & Connections editor, as its Edit button does. */
  openRegionTotals(): Promise<void>;
  /** Remove Region totals' status filter in the editor and save it. */
  showAllStatuses(): Promise<void>;
  /** Refresh every query, tint the Report cells that changed, and read Orders counted. */
  refreshAll(): Promise<void>;
  /** Add a batch of orders to the feed, then refresh and read Large orders. */
  addOrdersAndRefresh(): Promise<void>;
  undo(): void;
}

/** Mount the report, connect a query session to the in-memory sources, and refresh once. */
export function createQueriesScenario(host: HTMLElement): QueriesScenario {
  const controller = new AbortController();
  const listeners = createListeners();
  const encoder = new TextEncoder();
  const feed = Array.from({ length: FEED_START_ROWS }, (_, index) => feed_line(index));
  let grid: Grid | null = null;
  let shell_element: HTMLElement | null = null;
  let session: QuerySession | null = null;
  let dispose = () => {};
  let stop_flash = () => {};
  let fetches = 0;
  /** Region totals as the last refresh ran it, to tell a changed definition. */
  let refreshed_definition = "";
  let feed_changed = false;
  let last_refresh: RefreshReading | null = null;
  let refresh_change: FormulaChange | null = null;
  let orders_change: FormulaChange | null = null;
  let refreshing = false;

  // The host's only source access: the session never fetches by itself. Any
  // refresh (the steps, the ribbon or the panel) loads the feed here, so this
  // is where the tables catch up with the feed and the saved definition.
  const fetch_source = async (request: { sourceId: string }) => {
    fetches += 1;
    if (request.sourceId === REGIONS_SOURCE) {
      return { kind: "bytes" as const, bytes: encoder.encode(JSON.stringify(REGIONS)) };
    }
    refreshed_definition = JSON.stringify(region_totals());
    feed_changed = false;
    const csv = `Order,Date,Region,Status,Amount\n${feed.join("\n")}\n`;
    return { kind: "bytes" as const, bytes: encoder.encode(csv) };
  };

  const region_totals = (): SavedQuery | undefined =>
    grid?.store.getWorkbook().queries?.find((query) => query.id === REGION_TOTALS_ID);

  const report_values = (): CellScalar[] => {
    const values: CellScalar[] = [];
    for (let row = 0; row < REPORT_ROWS_USED; row++) {
      for (let col = 0; col < REPORT_COLS_USED; col++) {
        values.push(grid?.store.getCell({ sheet: REPORT_SHEET, row, col }).resolved ?? null);
      }
    }
    return values;
  };

  const formula_value = (label: ReportFormulaLabel): string => {
    const row = REPORT_FORMULAS.findIndex((formula) => formula.label === label);
    const format = REPORT_FORMULAS[row]?.format ?? COUNT;
    const value = grid?.store.getCell({
      sheet: REPORT_SHEET,
      row,
      col: FORMULA_LABEL_COL + 1,
    }).resolved;
    return typeof value === "number" ? formatNumber(value, format) : String(value ?? "");
  };

  /** Refresh All; tint the Report cells it changed and return `label` before and after. */
  const refresh_all = async (label: ReportFormulaLabel): Promise<FormulaChange> => {
    const current = grid;
    if (!session || !current) throw new Error("The query session is still connecting");
    // On phones the side panel covers the grid; close it so the changed cells show.
    if (host.clientWidth < PANEL_BESIDE_GRID_MIN_WIDTH) {
      host.querySelector<HTMLButtonElement>(".sheetwrite-panel-close")?.click();
    }
    const before = report_values();
    const before_value = formula_value(label);
    refreshing = true;
    listeners.notify();
    const started = performance.now();
    try {
      const result = await session.refreshAll({ signal: controller.signal });
      last_refresh = { status: result.status, milliseconds: performance.now() - started };
      if (result.status !== "applied") throw new Error(refresh_failure(result));
    } finally {
      refreshing = false;
      listeners.notify();
    }
    const changed: Range[] = report_values().flatMap((value, index) => {
      if (value === before[index]) return [];
      const row = Math.floor(index / REPORT_COLS_USED);
      const col = index % REPORT_COLS_USED;
      return [{ sheet: REPORT_SHEET, start: { row, col }, end: { row, col } }];
    });
    stop_flash();
    stop_flash = flashCells(current, changed);
    return { label, before: before_value, after: formula_value(label) };
  };

  /** The panel row of `name`, or null while Queries & Connections is closed. */
  const query_row = (name: string): HTMLElement | null =>
    Array.from(host.querySelectorAll<HTMLElement>(".sheetwrite-panel-card")).find(
      (row) => row.querySelector(".sheetwrite-panel-card-title")?.textContent === name,
    ) ?? null;

  /** The query open in the editor: its name field, once Edit filled it. */
  const editing = (): string | null => {
    const name = host.querySelector<HTMLInputElement>('[data-focus-key="query-name"]');
    return name === null || name.value === "" ? null : name.value;
  };

  const panel_button = (scope: ParentNode, label: string): HTMLButtonElement => {
    const button = Array.from(scope.querySelectorAll("button")).find(
      (candidate) => candidate.textContent === label,
    );
    if (button === undefined) throw new Error(`Queries & Connections has no ${label} button`);
    return button;
  };

  const open_queries_panel = async (): Promise<void> => {
    if (query_row(REGION_TOTALS_NAME) !== null) return;
    if (!shell_element) throw new Error("The report is still loading");
    pressRibbonCommand(shell_element, "Data", "queries");
    await element_appearing(() => query_row(REGION_TOTALS_NAME), "Queries & Connections");
  };

  const open_region_totals = async (): Promise<void> => {
    await open_queries_panel();
    if (editing() === REGION_TOTALS_NAME) return;
    const row = await element_appearing(() => query_row(REGION_TOTALS_NAME), "Region totals");
    const page_scroll = window.scrollY;
    panel_button(row, "Edit").click();
    // Edit focuses the name field, which scrolls the page to it. Keep the
    // page where the reader pressed the step, and scroll the panel instead,
    // so its source and steps show together.
    window.scrollTo({ top: page_scroll, behavior: "instant" });
    const steps = host.querySelector<HTMLElement>('ol[aria-label="Steps"]');
    const body = steps?.closest<HTMLElement>(".sheetwrite-panel-body");
    const editor = steps?.closest<HTMLElement>(".sheetwrite-panel-section");
    if (!steps || !body || !editor) return;
    const top_of = (element: HTMLElement) =>
      element.getBoundingClientRect().top - body.getBoundingClientRect().top + body.scrollTop;
    const steps_end = top_of(steps) + steps.offsetHeight;
    body.scrollTop = Math.min(top_of(editor), steps_end - body.clientHeight);
  };

  // The panel's fields change without a grid change; follow them so the steps
  // can say which query the editor shows.
  const panel_observer = new MutationObserver(() => listeners.notify());

  const ready = (async () => {
    const shell = await mountShowcaseShell(
      host,
      // Letter headers without filler columns: the grid ends with the report's columns.
      {
        workbook: queries_workbook(
          host.clientWidth >= PANEL_BESIDE_GRID_MIN_WIDTH
            ? host.clientWidth - SIDE_PANEL_WIDTH
            : host.clientWidth,
        ),
        presentation: "data-grid",
        addons: { queries: { fetchSource: fetch_source } },
      },
      controller.signal,
      [queriesAddon()],
    );
    if (!shell) return;
    grid = shell.grid;
    shell_element = shell.element;
    requireApplied(grid.applyRemoteOperations(report_operations()), "The report formulas");
    // The query engine's WASM loads with this grid, the only one given a source.
    session = await querySessionOf(grid);
    const stop_changes = grid.on("change", () => listeners.notify());
    dispose = () => {
      stop_changes();
      stop_flash();
      panel_observer.disconnect();
      shell.dispose();
    };
    if (controller.signal.aborted) return;
    await refresh_all("Orders counted");
    stop_flash();
    openAtTopLeft(grid);
    panel_observer.observe(host, { childList: true, subtree: true });
    // The side panel is 320 px wide; beside a narrower grid it would cover the
    // tables, so on phones the first step opens it.
    if (host.clientWidth >= PANEL_BESIDE_GRID_MIN_WIDTH) await open_queries_panel();
    host.addEventListener("input", () => listeners.notify(), { signal: controller.signal });
    listeners.notify();
  })();

  return {
    ready,
    subscribe: listeners.subscribe,
    snapshot() {
      const query = region_totals();
      return {
        feedRows: feed.length,
        fetches,
        shippedOnly: keeps_shipped_only(query),
        editing: editing(),
        definitionChanged: JSON.stringify(query) !== refreshed_definition,
        feedChanged: feed_changed,
        lastRefresh: last_refresh,
        refreshChange: refresh_change,
        ordersChange: orders_change,
        refreshing,
        formulas: REPORT_FORMULAS.map((formula) => ({
          label: formula.label,
          src: formula.src,
          value: formula_value(formula.label),
        })),
      };
    },
    openRegionTotals: open_region_totals,
    async showAllStatuses() {
      await open_region_totals();
      const steps = await element_appearing(
        () => host.querySelector<HTMLElement>('ol[aria-label="Steps"]'),
        "The step editor",
      );
      // Remove the status filter in the editor and save, as a reader would.
      const filter = Array.from(steps.children).find(
        (step) =>
          step.querySelector<HTMLSelectElement>('select[aria-label="Step kind"]')?.value ===
            "filter" &&
          /status/i.test(
            step.querySelector<HTMLInputElement>('input[aria-label="Step"]')?.value ?? "",
          ),
      );
      if (filter === undefined) return;
      panel_button(filter, "Remove step").click();
      const form = steps.closest("form");
      if (form === null) throw new Error("The step editor has no form");
      form.requestSubmit();
      listeners.notify();
    },
    async refreshAll() {
      refresh_change = await refresh_all("Orders counted");
      listeners.notify();
    },
    async addOrdersAndRefresh() {
      const start = feed.length;
      for (let index = start; index < start + FEED_BATCH_ROWS; index++) feed.push(feed_line(index));
      feed_changed = true;
      listeners.notify();
      orders_change = await refresh_all("Large orders");
      listeners.notify();
    },
    undo() {
      if (!grid) throw new Error("The report is still loading");
      grid.undo();
    },
    dispose() {
      controller.abort();
      dispose();
      grid = null;
      session = null;
    },
  };
}
