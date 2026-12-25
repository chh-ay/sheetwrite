/**
 * "Your customers build the report": a pivot table of made-up orders. The
 * reader groups them in another way, and each order's square moves to its new
 * row.
 */
import {
  type CellScalar,
  createGrid,
  type DocumentOp,
  type Grid,
  type GridEngineOptions,
  type MergeRange,
  type PivotDefinition,
  type SheetId,
} from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";

import {
  inWords,
  cellAt,
  count,
  entry,
  followInBar,
  MIDDLE,
  onThemeChange,
  pageGridTheme,
  part,
  points,
  QUIET,
  sized,
  solid,
  standAt,
} from "./page-sheet.js";
import {
  choiceCells,
  choiceOf,
  type Choice,
  type Chosen,
  labelCells,
  measureReport,
  REPORT,
  reportColors,
  reportLooks,
  type ReportView,
  styled,
} from "./report-layout.js";
import {
  createOrderSquares,
  type Field,
  FIELD_ITEMS,
  FIELDS,
  madeUpOrders,
  type Order,
  type OrderSquares,
  TABLE_COLUMNS,
  type TableLine,
} from "./report-orders.js";

const DATA = "orders";
/** A sheet that nobody sees. */
const OPEN = "open";
const REPORT_PIVOT = "report";
const OPEN_PIVOT = "open";
const OPEN_ROWS = 40;
const HIDDEN_COLUMN_PX = 90;
const TITLE = "Your customers\nbuild the report";
const DATA_FIELDS = [...FIELDS, "Revenue"] as const;
const REVENUE_FIELD = FIELDS.length;
/** The most rows that a table can have here. */
const MOST_TABLE_ROWS = 28;
const OPERATIONS_AT_ONCE = 2_000;
const GROUP_LABEL_PX = 13;
const RESIZE_WAIT_MS = 100;
const PIVOT_WAIT_MS = 30;
const PIVOT_WAITS = 100;

function definition(view: ReportView, chosen: Chosen): PivotDefinition {
  return {
    id: REPORT_PIVOT,
    name: "Report",
    source: {
      range: {
        sheet: DATA,
        start: { row: 0, col: 0 },
        end: { row: view.orders, col: REVENUE_FIELD },
      },
    },
    anchor: { row: view.top + view.tableRow, col: 0 },
    rows: [FIELDS.indexOf(chosen.rows), FIELDS.indexOf(chosen.columns)],
    columns: [],
    autofitColumns: false,
    layout: "compact",
    subtotals: "top",
    compactIndent: 2,
    rowHeaderCaption: chosen.rows,
    values: [
      chosen.show === "Orders"
        ? { field: REVENUE_FIELD, aggregation: "COUNT", name: "Orders" }
        : // Without the space at its end, the name would be that of the source's own column.
          { field: REVENUE_FIELD, aggregation: "SUM", name: "Revenue ", numberFormat: "$#,##0" },
    ],
  };
}

function report_merges(view: ReportView): MergeRange[] {
  const { places, top } = view;
  const merges = [places.title, places.lead, places.note].map(([row, col, rows, columns]) => ({
    r0: top + row,
    c0: col,
    r1: top + row + rows - 1,
    c1: col + columns - 1,
  }));
  if (view.kind === "phone") {
    for (const { row, col } of choiceCells(view)) {
      merges.push({ r0: row, c0: col, r1: row + 1, c1: col });
    }
  }
  return merges;
}

async function create_report_grid(
  host: HTMLElement,
  view: ReportView,
  engine: GridEngineOptions,
): Promise<Grid> {
  const theme = () => ({ ...pageGridTheme(), headerHeight: 0, rowHeaderWidth: view.gutter });
  const grid = await createGrid(host, {
    engine,
    workbook: {
      activeSheet: REPORT,
      sheets: [
        {
          id: REPORT,
          name: "Report",
          rowCount: view.top + view.rows,
          merges: report_merges(view),
          columns: view.widths.map((width, col) => ({
            key: `r${col}`,
            header: "",
            width,
            cellStyle: MIDDLE,
          })),
        },
        {
          id: OPEN,
          name: "Open",
          rowCount: OPEN_ROWS,
          columns: Array.from({ length: TABLE_COLUMNS }, (_, col) => ({
            key: `o${col}`,
            header: "",
            width: HIDDEN_COLUMN_PX,
          })),
        },
        {
          id: DATA,
          name: "Orders",
          rowCount: view.orders + 1,
          columns: DATA_FIELDS.map((name) => ({
            key: name,
            header: name,
            width: HIDDEN_COLUMN_PX,
          })),
        },
      ],
    },
    theme: theme(),
    minColumns: view.widths.length,
    config: { ...QUIET, contextMenu: false },
  });
  // The reader may have chosen the other theme while the add-on loaded.
  grid.replaceTheme(theme());
  // A press on the pivot would open its field list over the sheet. The choices above do its work here.
  grid.openPanel = () => {};
  return grid;
}

function write_orders(grid: Grid, orders: readonly Order[]): void {
  const cells = DATA_FIELDS.flatMap((name, col) => [
    entry(DATA, 0, col, name),
    ...orders.map((order, row) => entry(DATA, row + 1, col, order[name])),
  ]);
  for (let from = 0; from < cells.length; from += OPERATIONS_AT_ONCE) {
    grid.applyRemoteOperations(cells.slice(from, from + OPERATIONS_AT_ONCE));
  }
}

/** The two fields that group a pivot's rows. */
function groups_of({ rows }: PivotDefinition): { outer: Field; inner: Field } | null {
  const [outer, inner] = rows.map((field) => FIELDS[field]);
  return rows.length === 2 && outer && inner ? { outer, inner } : null;
}

/**
 * The rows of a table as it stands: which item of the outer or the inner field
 * each one shows. Null while the pivot's parts still load.
 */
function lines_of(
  grid: Grid,
  sheet: SheetId,
  id: string,
  { itemNames: item_names }: PivotDefinition,
  { outer, inner }: { outer: Field; inner: Field },
): TableLine[] | null {
  const result = grid.getPivotResult(sheet, id);
  if (result?.status !== "ok") return null;
  // The reader can give an item another name by typing over it.
  const item_of = (field: Field, label: CellScalar): string | undefined => {
    const renamed = item_names?.find((each) => FIELDS[each.field] === field && each.name === label);
    const item = renamed?.item ?? label;
    return FIELD_ITEMS[field].find((each) => each === item);
  };
  return Array.from({ length: result.rows - result.headerRows }, (_, index) => {
    const at = result.headerRows + index;
    const label = result.cells[at * result.cols] ?? null;
    const of_outer = item_of(outer, label);
    if (of_outer !== undefined) return { at, outer: of_outer };
    const of_inner = item_of(inner, label);
    return of_inner === undefined ? { at } : { at, inner: of_inner };
  });
}

class Report {
  readonly #section: HTMLElement;
  readonly #host: HTMLElement;
  readonly #canvas: HTMLCanvasElement;
  readonly #lead: string;
  readonly #orders = madeUpOrders();
  readonly #squares: OrderSquares;
  readonly #chosen: Chosen = { rows: "Region", columns: "Channel", show: "Orders" };
  #view: ReportView;
  #shown: Grid | undefined;
  #is_any_closed = false;
  /** How long the pivot table took for the last choice, until the reader points at a square. */
  #took: number | null = null;
  #pointed = -1;
  /** The table that the squares show now. */
  #seen = "";
  /** The table that the sheet with every group open has now. */
  #opened = "";
  #next_read = 0;

  private constructor(section: HTMLElement) {
    this.#section = section;
    this.#host = part<HTMLElement>(section, "#pivot");
    this.#canvas = part<HTMLCanvasElement>(section, ".orders");
    this.#lead = part(section, ".lead").textContent ?? "";
    this.#squares = createOrderSquares(section, this.#canvas, this.#orders);
    this.#view = measureReport(section);
  }

  static async open(section: HTMLElement): Promise<Report> {
    const report = new Report(section);
    await report.#build({ addons: [pivotsAddon()] });
    report.#listen();
    return report;
  }

  get #grid(): Grid {
    if (this.#shown === undefined) throw new Error("The report has no grid yet");
    return this.#shown;
  }

  /** Builds the sheet again for the window or the theme as they are now. */
  async rebuild(): Promise<void> {
    this.#grid.destroy();
    this.#view = measureReport(this.#section);
    await this.#build();
    await this.settle();
  }

  /** Puts the squares in their places without a flight, once the table is there. */
  async settle(): Promise<void> {
    // The pivot's parts load with its first use.
    for (let turn = 0; turn < PIVOT_WAITS && !this.#read_table(); turn++) {
      await new Promise((resolve) => setTimeout(resolve, PIVOT_WAIT_MS));
    }
    this.#squares.land();
  }

  /** Follows the window's width; a change of height alone only needs a new picture. */
  followSize(): void {
    let later: ReturnType<typeof setTimeout> | undefined;
    new ResizeObserver(() => {
      if (this.#section.clientWidth === this.#view.width) {
        this.#squares.redraw();
        return;
      }
      clearTimeout(later);
      later = setTimeout(() => void this.rebuild(), RESIZE_WAIT_MS);
    }).observe(this.#section);
  }

  async #build(engine: GridEngineOptions = {}): Promise<void> {
    const view = this.#view;
    const { places, top } = view;
    const grid = await create_report_grid(this.#host, view, engine);
    this.#shown = grid;
    // Over the cells, under the grid's own menus.
    this.#host.append(this.#canvas);
    grid.applyRemoteOperations([
      entry(REPORT, top + places.title[0], places.title[1], TITLE),
      entry(REPORT, top + places.lead[0], places.lead[1], this.#lead),
      this.#note(this.#rest_note()),
      ...labelCells(view).map(({ label, row, col }) => entry(REPORT, row, col, label)),
      ...choiceCells(view).map(({ choice, row, col }) => entry(REPORT, row, col, choice.value)),
      ...reportLooks(view, this.#chosen, reportColors(this.#section)),
    ]);
    write_orders(grid, this.#orders.slice(0, view.orders));
    grid.applyRemoteOperations([
      { op: "setPivot", sheet: REPORT, pivot: definition(view, this.#chosen) },
    ]);
    this.#seen = this.#opened = "";
    grid.on("change", () => this.#follow_table());
    followInBar(grid, this.#host);
    grid.setSelection({ kind: "cell", addr: cellAt(REPORT, top + places.pivot + 2, 1) });
    standAt(this.#host, top);
  }

  #note(text: string): DocumentOp {
    const { places, top } = this.#view;
    return entry(REPORT, top + places.note[0], places.note[1], text);
  }

  #rest_note(): string {
    const { column, orders, row, square } = this.#view;
    if (this.#took !== null) {
      return `${count(orders)} orders grouped again in ${inWords(this.#took)}, in your browser.`;
    }
    const holds = (side: number): number => (column / side) * (row / side);
    return this.#is_any_closed
      ? `One cell holds ${holds(square)} orders, and ${holds(square / 2)} beside a closed group.`
      : `One cell holds ${holds(square)} orders. Point at a square to see its order.`;
  }

  /** The reader closed, filtered or sorted the table, or chose other groups, or took one of these back. */
  #follow_table(): void {
    cancelAnimationFrame(this.#next_read);
    this.#next_read = requestAnimationFrame(() => this.#read_table());
  }

  /** Reads what the table shows now, and sends the squares there. False while the pivot's parts still load. */
  #read_table(): boolean {
    const pivot = this.#grid.getPivots(REPORT).find(({ id }) => id === REPORT_PIVOT);
    const groups = pivot ? groups_of(pivot) : null;
    if (!pivot || !groups) return true;
    const key = this.#open_every_group(pivot);
    const shown = lines_of(this.#grid, REPORT, REPORT_PIVOT, pivot, groups);
    const all = lines_of(this.#grid, OPEN, OPEN_PIVOT, pivot, groups);
    if (shown === null || all === null) return false;
    const state = JSON.stringify([key, shown, all]);
    if (state === this.#seen) return true;
    this.#seen = state;
    const chosen = this.#chosen;
    chosen.rows = groups.outer;
    chosen.columns = groups.inner;
    const [value] = pivot.values;
    chosen.show =
      value && "aggregation" in value && value.aggregation === "SUM" ? "Revenue" : "Orders";
    for (const button of this.#section.querySelectorAll<HTMLElement>(".choice button")) {
      const choice = choiceOf(button);
      if (choice) button.setAttribute("aria-pressed", String(chosen[choice.name] === choice.value));
    }
    const { rows, columns } = chosen;
    this.#is_any_closed = this.#squares.place(this.#view, { rows, columns, shown, all });
    this.#paint_table(shown);
    return true;
  }

  /**
   * Keeps the same table with every group open on the sheet that nobody sees:
   * it names the orders in a closed group. The result changes with the table.
   */
  #open_every_group({ collapsed: _collapsed, ...open }: PivotDefinition): string {
    const key = JSON.stringify([
      open.rows,
      open.filters,
      open.labelFilters,
      open.valueFilters,
      open.sort,
      open.itemNames,
      open.values,
    ]);
    if (key !== this.#opened) {
      this.#opened = key;
      const pivot = { ...open, id: OPEN_PIVOT, name: "Open", anchor: { row: 0, col: 0 } };
      this.#grid.applyRemoteOperations([{ op: "setPivot", sheet: OPEN, pivot }]);
    }
    return key;
  }

  /** The colors of the choices and of the table's first and last row, which move with its length. */
  #paint_table(shown: readonly TableLine[]): void {
    const view = this.#view;
    const first = view.top + view.tableRow;
    const colors = reportColors(this.#section);
    const fill = solid(colors.head);
    const last = shown.at(-1);
    const has_total = last && last.outer === undefined && last.inner === undefined;
    this.#grid.applyRemoteOperations([
      ...reportLooks(view, this.#chosen, colors),
      styled(first, 0, first + MOST_TABLE_ROWS - 1, 1, null),
      styled(first, 0, first, 1, { fill }),
      styled(first, 1, first, 1, { fill, alignment: { horizontal: "right" } }),
      // The grid draws the box that closes a group as large as the label's letters, but gives it the
      // same room at every size. Goes when core gives it as much room as it needs.
      ...shown
        .filter(({ outer }) => outer !== undefined)
        .map(({ at }) =>
          styled(first + at, 0, first + at, 0, { font: { size: points(sized(GROUP_LABEL_PX)) } }),
        ),
      ...(has_total ? [styled(first + last.at, 0, first + last.at, 1, { fill })] : []),
      this.#note(this.#rest_note()),
    ]);
  }

  #choose(choice: Choice): void {
    const chosen = this.#chosen;
    if (choice.name === "show") chosen.show = choice.value;
    else {
      const other = choice.name === "rows" ? "columns" : "rows";
      // The same field twice makes no table: the two change places.
      if (chosen[other] === choice.value) chosen[other] = chosen[choice.name];
      chosen[choice.name] = choice.value;
    }
    this.#pointed = -1;
    this.#squares.point(-1);
    // One step for Undo; the squares follow the table.
    const start = performance.now();
    const result = this.#grid.setPivot(definition(this.#view, chosen), REPORT);
    this.#took = performance.now() - start;
    if (result.status !== "applied") {
      throw new Error(`The report was not built: ${JSON.stringify(result)}`);
    }
  }

  #point({ clientX: client_x, clientY: client_y }: PointerEvent): void {
    const next = this.#squares.orderAt(client_x, client_y);
    if (next === this.#pointed) return;
    this.#pointed = next;
    this.#took = null;
    const order = this.#orders[next];
    const text = order
      ? `Order ${count(next + 1)}: ${order.Product}, ${order.Region}, ${order.Channel}, ${order.Quarter}, $${order.Revenue}`
      : this.#rest_note();
    this.#grid.applyRemoteOperations([this.#note(text)]);
    this.#squares.point(next);
  }

  #listen(): void {
    const host = this.#host;
    host.addEventListener("pointermove", (event) => this.#point(event));
    host.addEventListener("pointerdown", (event) => this.#point(event));
    // As in Excel, a double click on a number would put its orders on a new sheet, in place of this one.
    host.addEventListener("dblclick", (event) => event.stopPropagation(), { capture: true });
    // The scene is as high as its grid, so the wheel belongs to the page.
    host.addEventListener("wheel", (event) => event.stopPropagation(), {
      capture: true,
      passive: true,
    });
    host.addEventListener("click", () => {
      const selection = this.#grid.getSelection();
      if (selection?.kind !== "cell") return;
      const { row, col } = selection.addr;
      const pressed = choiceCells(this.#view).find((each) => each.row === row && each.col === col);
      if (pressed) this.#choose(pressed.choice);
    });
    // By keyboard and screen reader: the same choices as buttons.
    part(this.#section, ".choose").addEventListener("click", ({ target }) => {
      const button = target instanceof Element ? target.closest("button") : null;
      const choice = button ? choiceOf(button) : undefined;
      if (choice) this.#choose(choice);
    });
  }
}

export async function startReport(section: HTMLElement): Promise<void> {
  const report = await Report.open(section);
  onThemeChange(() => void report.rebuild());
  report.followSize();
  await report.settle();
  section.toggleAttribute("data-running", true);
}
