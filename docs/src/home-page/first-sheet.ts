/**
 * The home page's first screen is one running grid: the headline, the button,
 * the install command and the sentence are its cells. Nothing lies over it.
 */
import {
  type CellScalar,
  type ChangeEvent,
  createGrid,
  type DocumentOp,
  type Grid,
  type GridEngineOptions,
  type Range,
  type Style,
  type Theme,
} from "@sheetwrite/core";

import { CELL_CODE_FONT } from "./code-font.js";
import {
  colorsOf,
  type BarCell,
  cellAt,
  entry,
  inWords,
  MIDDLE,
  onThemeChange,
  pageColumns,
  pageGridTheme,
  pageKind,
  pageUnit,
  part,
  points,
  QUIET,
  showInBar,
  sized,
  solid,
  titleScale,
} from "./page-sheet.js";
import {
  cellName,
  cellOf,
  firstCell,
  isFormula,
  MERGED_PARTS,
  PACKAGE_MANAGERS,
  PLAN_COLUMNS,
  PLAN_FORMULAS,
  PLAN_ROWS,
  type PlanContent,
  planChart,
  rangeOf,
  SHEET_LAYOUTS,
  sheetCells,
  type SheetLayout,
  WEST_UNITS,
} from "./plan.js";

export const HOME_SHEET = "home";
const ROW_PX = 32;
const PATCH_LIMIT = 500;
/** An edit that seems to take longer was not timed from its start. */
const TIMED_MS = 50;
const COPIED_MS = 1_500;
const REFERENCE = /[A-Z]\d+(?::[A-Z]\d+)?/g;
const RANGE_COLORS = ["--ref-1", "--ref-2", "--ref-3"] as const;
const RANGE_ALPHA = "38";
const EDIT_START_EVENTS = ["keydown", "pointerdown", "pointerup", "paste", "focusout"] as const;

interface SheetNow {
  /** The layout and its scale: with another key the sheet is built anew. */
  readonly key: string;
  readonly layout: SheetLayout;
  readonly widths: readonly number[];
  readonly column: number;
  readonly gutter: number;
  readonly chartWidth: number;
  readonly cells: ReadonlyMap<string, PlanContent>;
}

function describe(width: number, manager?: string): SheetNow {
  const kind = pageKind();
  const layout = SHEET_LAYOUTS[kind];
  const { widths, whole, column, gutter } = pageColumns(width);
  const cells = sheetCells(layout);
  if (manager !== undefined) cells.set(firstCell(layout.manager), manager);
  return {
    key: `${kind} ${pageUnit()} ${titleScale()}`,
    layout,
    widths,
    column,
    gutter,
    chartWidth: (layout.chart.columns ?? whole - layout.chart.col) * column,
    cells,
  };
}

/** An edit of the plan, or `null` when the sheet was built anew. */
export type PlanListener = (event: ChangeEvent | null) => void;

/** The first sheet, as the rest of the page sees it. */
export class FirstSheet {
  private readonly start: HTMLElement;
  private readonly host: HTMLElement;
  private readonly colors: HTMLElement;
  private readonly listeners = new Set<PlanListener>();
  private now: SheetNow;
  private shown: Grid | undefined;
  private edit_started = -Infinity;
  private results_before: CellScalar[] | undefined;

  private constructor(page: HTMLElement) {
    this.start = part(page, ".start");
    this.host = part(page, "#plan");
    this.colors = page;
    this.now = describe(this.start.clientWidth);
  }

  static async open(page: HTMLElement, engine: GridEngineOptions): Promise<FirstSheet> {
    const sheet = new FirstSheet(page);
    await sheet.build(engine);
    sheet.follow_page();
    return sheet;
  }

  private get grid(): Grid {
    if (this.shown === undefined) throw new Error("The first sheet has no grid yet");
    return this.shown;
  }

  private follow_page(): void {
    showInBar(this.barCell(this.west));
    this.listen_to_pointer();
    for (const type of EDIT_START_EVENTS) {
      this.host.addEventListener(type, () => this.markEditStart(), { capture: true });
    }
    this.onPlanChange((event) => this.time_edit(event));
    new ResizeObserver(() => this.resize()).observe(this.start);
    onThemeChange(() => this.paint());
  }

  /** The cell of the units sold in the West. */
  get west(): string {
    return this.planCell(WEST_UNITS.row, WEST_UNITS.col);
  }

  /** What the plan says in words. */
  get sentence(): string {
    return String(this.valueAt(firstCell(this.now.layout.sentence)));
  }

  get planRow(): number {
    return this.now.layout.plan;
  }

  planCell(row: number, col: number): string {
    return cellName({ row: this.now.layout.plan + row, col });
  }

  valueAt(name: string): CellScalar {
    return this.grid.store.getCell(this.address(name)).resolved;
  }

  /** What the reader would edit in this cell: its formula or its value. */
  inputAt(name: string): string | number {
    const value = this.grid.store.getFormula(this.address(name)) ?? this.valueAt(name) ?? "";
    return typeof value === "number" ? value : String(value);
  }

  /** The reader's own edit: one step for Undo. */
  enter(name: string, content: PlanContent): void {
    this.grid.applyTransaction({ patches: [this.operation(name, content)] });
  }

  /** Runs now, after every edit, and after the sheet was built anew. */
  onPlanChange(listener: PlanListener): void {
    this.listeners.add(listener);
    listener(null);
  }

  /** The time of the next change counts from here. */
  markEditStart(): void {
    this.edit_started = performance.now();
  }

  /** Reports how long the last edit took and how many formulas it changed. */
  onTimed: (ms: number, formulas: number) => void = () => {};

  barCell(name: string): BarCell {
    return {
      name,
      input: () => String(this.inputAt(name)),
      write: (content) => this.enter(name, content),
    };
  }

  private address(name: string) {
    const { row, col } = cellOf(name);
    return cellAt(HOME_SHEET, row, col);
  }

  private operation(name: string, content: PlanContent): DocumentOp {
    const { row, col } = cellOf(name);
    return entry(HOME_SHEET, row, col, content);
  }

  /** The page's own writing, which the reader's Undo doesn't take back. */
  private write(operations: readonly DocumentOp[]): void {
    for (let from = 0; from < operations.length; from += PATCH_LIMIT) {
      this.grid.applyRemoteOperations(operations.slice(from, from + PATCH_LIMIT));
    }
  }

  private color(name: string): string {
    return colorsOf(this.colors)(name);
  }

  private theme(): Partial<Theme> {
    return { ...pageGridTheme(), rowHeaderWidth: this.now.gutter };
  }

  private chart(now: SheetNow) {
    return planChart({
      sheet: HOME_SHEET,
      layout: now.layout,
      width: now.chartWidth,
      rowHeight: sized(ROW_PX),
      unit: pageUnit(),
      color: this.color("--green"),
    });
  }

  /** The cells' looks, from the page's own colors. */
  private looks(): readonly (readonly [cells: string, style: Style])[] {
    const { layout } = this.now;
    const last = PLAN_ROWS.length - 1;
    const plan = (from: string, to: string): string => `${from}:${to}`;
    const ink = this.color("--ink");
    return [
      [
        layout.title,
        {
          font: {
            name: "Archivo Expanded",
            bold: true,
            size: points(sized(layout.titleSize * titleScale())),
            color: ink,
          },
          alignment: { wrapText: true },
        },
      ],
      [
        layout.lead,
        {
          font: { size: points(sized(layout.leadSize)), color: ink },
          alignment: { wrapText: true, vertical: "top" },
        },
      ],
      [
        layout.go,
        {
          font: {
            bold: true,
            underline: "none",
            size: points(sized(16)),
            color: this.color("--on-green"),
          },
          fill: solid(this.color("--green")),
          alignment: { horizontal: "center" },
        },
      ],
      [
        layout.copy,
        {
          font: { bold: true, color: this.color("--green") },
          alignment: { horizontal: "center" },
        },
      ],
      [layout.command, { font: { name: CELL_CODE_FONT }, fill: solid(this.color("--code-paper")) }],
      [plan(this.planCell(0, 0), this.planCell(0, PLAN_COLUMNS - 1)), { font: { bold: true } }],
      [
        plan(this.planCell(last, 0), this.planCell(last, PLAN_COLUMNS - 1)),
        { font: { bold: true } },
      ],
      [
        plan(this.planCell(0, 1), this.planCell(last, PLAN_COLUMNS - 1)),
        { alignment: { horizontal: "right" } },
      ],
      [
        plan(this.planCell(1, 2), this.planCell(last, PLAN_COLUMNS - 1)),
        { numberFormat: { code: "$#,##0" } },
      ],
      [
        layout.sentence,
        {
          font: { size: points(sized(layout.sentenceSize)) },
          alignment: { wrapText: true, vertical: "top" },
        },
      ],
      [layout.hint, { font: { color: this.color("--soft"), size: points(sized(16)) } }],
    ];
  }

  /** Paints the grid, its cells and its chart in the page's present colors. */
  private paint(): void {
    this.grid.replaceTheme(this.theme());
    this.write(
      this.looks().map(([cells, style]) => ({
        op: "setRangeStyle",
        range: rangeOf(HOME_SHEET, cells),
        style,
      })),
    );
    this.write([{ op: "setChart", sheet: HOME_SHEET, chart: this.chart(this.now) }]);
  }

  /** Makes the sheet that `now` describes. */
  private async build(engine: GridEngineOptions = {}): Promise<void> {
    const { layout, widths, cells } = this.now;
    const merges = MERGED_PARTS.map((name) => rangeOf(HOME_SHEET, layout[name]))
      .filter(({ start, end }) => start.row !== end.row || start.col !== end.col)
      .map(({ start, end }) => ({ r0: start.row, c0: start.col, r1: end.row, c1: end.col }));
    const grid = await createGrid(this.host, {
      engine,
      workbook: {
        activeSheet: HOME_SHEET,
        sheets: [
          {
            id: HOME_SHEET,
            name: "Home",
            rowCount: layout.rows,
            merges,
            columns: widths.map((width, index) => ({
              key: `c${index}`,
              header: "",
              width,
              cellStyle: MIDDLE,
            })),
            charts: [this.chart(this.now)],
            hyperlinks: [
              {
                id: "go",
                ranges: [rangeOf(HOME_SHEET, layout.go)],
                target: { kind: "external", url: part<HTMLAnchorElement>(this.start, ".go").href },
              },
            ],
            validationRules: [
              {
                id: "manager",
                range: rangeOf(HOME_SHEET, firstCell(layout.manager)),
                condition: { kind: "list", values: [...PACKAGE_MANAGERS] },
                policy: "reject",
              },
            ],
          },
        ],
      },
      theme: this.theme(),
      hyperlinkActivation: "event-only",
      config: { ...QUIET, contextMenu: false },
    });
    this.shown = grid;
    this.write(Array.from(cells, ([name, content]) => this.operation(name, content)));
    // The reader may have chosen the other theme while the engine loaded.
    this.paint();
    grid.setSelection({ kind: "cell", addr: this.address(this.west) });
    this.connect(grid);
    this.place_arrow();
  }

  /** Builds the sheet for another layout; what the reader typed into the plan comes along. */
  private async rebuild(width: number): Promise<void> {
    const { now } = this;
    const typed = PLAN_ROWS.flatMap((line, row) =>
      line.flatMap((_, col) => {
        const name = this.planCell(row, col);
        const input = this.inputAt(name);
        // A formula moves with the plan, so only its own cell's text tells whether it was changed.
        return input === (now.cells.get(name) ?? "") ? [] : [{ row, col, input }];
      }),
    );
    const manager = this.valueAt(firstCell(now.layout.manager));
    this.grid.destroy();
    this.now = describe(width, String(manager));
    await this.build();
    showInBar(this.barCell(this.west));
    if (typed.length > 0) {
      this.write(
        typed.map(({ row, col, input }) => this.operation(this.planCell(row, col), input)),
      );
    }
    this.results_before = undefined;
    this.tell(null);
  }

  /** One way for every change of size: it ends in the same sheet as loading at that size. */
  private resize(): void {
    const width = this.start.clientWidth;
    const next = describe(width);
    const { now } = this;
    if (next.key !== now.key) {
      void this.rebuild(width);
      return;
    }
    const changed: DocumentOp[] = next.widths.flatMap((each, col) =>
      each === now.widths[col]
        ? []
        : [{ op: "setColumn", sheet: HOME_SHEET, col, patch: { width: each } }],
    );
    if (changed.length === 0) return;
    if (next.chartWidth !== now.chartWidth) {
      changed.push({ op: "setChart", sheet: HOME_SHEET, chart: this.chart(next) });
    }
    this.now = { ...next, cells: now.cells };
    this.write(changed);
    this.place_arrow();
  }

  /** The list's button, where Excel has it, but in the cell and always there: one sees that it is a list. */
  private place_arrow(): void {
    const { start, end } = rangeOf(HOME_SHEET, this.now.layout.manager);
    const arrow = part<HTMLElement>(this.start, ".list-arrow");
    const row = sized(ROW_PX);
    const room = (end.row - start.row + 1) * row;
    arrow.style.left = `${this.now.gutter + (end.col + 1) * this.now.column - sized(28)}px`;
    arrow.style.top = `${start.row * row + (room - sized(24)) / 2}px`;
  }

  private tell(event: ChangeEvent | null): void {
    for (const listener of this.listeners) listener(event);
  }

  private connect(grid: Grid): void {
    let selected = this.west;
    const mark = (): void => {
      const source = String(grid.store.getFormula(this.address(selected)) ?? "");
      const names = isFormula(source)
        ? new Set(source.replaceAll(/"[^"]*"/g, "").match(REFERENCE))
        : new Set<string>();
      grid.highlightCells(
        names.size === 0
          ? null
          : Array.from(names, (name, index): Range & { color: string } => ({
              ...rangeOf(HOME_SHEET, name),
              color: `${this.color(RANGE_COLORS[index % RANGE_COLORS.length] ?? RANGE_COLORS[0])}${RANGE_ALPHA}`,
            })),
      );
    };
    grid.on("selection", ({ sheetFocus: focus }) => {
      if (!focus) return;
      selected = cellName(focus);
      showInBar(this.barCell(selected));
      mark();
    });
    grid.on("change", (event) => {
      if (event.changes.some(({ addr }) => cellName(addr) === selected)) {
        showInBar(this.barCell(selected));
      }
      mark();
      this.tell(event);
    });
    grid.on("hyperlink-activate", () => {
      location.assign(part<HTMLAnchorElement>(this.start, ".go").href);
    });
  }

  private time_edit(event: ChangeEvent | null): void {
    const time = performance.now() - this.edit_started;
    if (event?.source === "remote") return;
    const before = this.results_before;
    const after = PLAN_FORMULAS.map(({ row, col }) => this.valueAt(this.planCell(row, col)));
    this.results_before = after;
    if (event === null || before === undefined || time > TIMED_MS) return;
    const changed = after.filter((value, index) => value !== before[index]).length;
    if (changed === 0) return;
    this.onTimed(time, changed);
    this.write([
      this.operation(
        firstCell(this.now.layout.hint),
        `1 edit, ${changed} formulas: ${inWords(time)}, in your browser.`,
      ),
    ]);
  }

  private is_on(event: MouseEvent, cells: string): boolean {
    const { start, end } = rangeOf(HOME_SHEET, cells);
    const box = this.start.getBoundingClientRect();
    const col = Math.floor((event.clientX - box.left - this.now.gutter) / this.now.column);
    const row = Math.floor((event.clientY - box.top) / sized(ROW_PX));
    return row >= start.row && row <= end.row && col >= start.col && col <= end.col;
  }

  /** A press on "npm" opens its list at once, or closes it, and one on "Copy" copies the command. */
  private listen_to_pointer(): void {
    const is_list_open = (): boolean =>
      this.host.querySelector(".sheetwrite-validation-list")?.checkVisibility() === true;
    const press_key = (key: string, alt = false): void => {
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", {
          key,
          code: key,
          altKey: alt,
          bubbles: true,
          cancelable: true,
        }),
      );
    };
    let was_open = false;
    this.host.addEventListener(
      "pointerdown",
      () => {
        was_open = is_list_open();
      },
      { capture: true },
    );
    this.host.addEventListener("click", (event) => {
      const { layout } = this.now;
      if (this.is_on(event, layout.copy)) void this.copy_command();
      if (!this.is_on(event, layout.manager)) return;
      if (was_open) {
        if (is_list_open()) press_key("Escape");
        return;
      }
      this.grid.setSelection({
        kind: "cell",
        addr: this.address(firstCell(layout.manager)),
      });
      press_key("ArrowDown", true);
    });
  }

  private async copy_command(): Promise<void> {
    const say = (text: string): void =>
      this.write([this.operation(firstCell(this.now.layout.copy), text)]);
    const command = String(this.valueAt(firstCell(this.now.layout.command)));
    try {
      await navigator.clipboard.writeText(command);
      say("Copied");
    } catch {
      say("Not copied");
    }
    setTimeout(() => say("Copy"), COPIED_MS);
  }
}
