import type {
  PivotAggregation,
  PivotDefinition,
  PivotShowValuesAs,
  PivotSource,
} from "../../packages/core/src/types/pivot.js";
import { rangeOf } from "./definitions.js";
import { qualified, type Seed, type SeedCalls, varied } from "./formulas.js";
import { cellName, columnName } from "./observe.js";
import type { Random } from "./random.js";
import type { Axis, CellInput, EngineCase, Rect, Step, Storage, WriteMethod } from "./types.js";

const DATA_COLS = 5;
const NAMES = ["Total", "Rate", "Block", "Pick"];
const WORDS = ["pen", "Ink", "pad", "PEN", "north", "South", "", "12", "x*", "Jan 5, 2024", "#N/A"];
const AGGREGATIONS: readonly PivotAggregation[] = [
  "SUM",
  "COUNT",
  "AVERAGE",
  "MIN",
  "MAX",
  "COUNTA",
  "DISTINCTCOUNT",
  "PRODUCT",
  "STDEV",
  "VARP",
];
const SHOWN_AS: readonly PivotShowValuesAs[] = [
  "percentOfGrandTotal",
  "percentOfColumnTotal",
  "percentOfRowTotal",
  "index",
];
/** Dense cells a small workbook may hold before its sheets go to local pages. */
const SMALL_DENSE_LIMIT = 300;
const LAST_ROW = 1_048_576;

interface SheetModel {
  index: number;
  name: string;
  rows: number;
  cols: number;
  /** Rows of generated data below the header, from row 2. */
  data: number;
  live: boolean;
}

/**
 * Builds a workbook and a sequence of edits on it. It follows the sheets'
 * sizes only roughly: the engine refuses an edit outside a sheet, and what it
 * answers then is compared like any other result.
 */
export class EditSequence {
  readonly steps: Step[] = [];
  private readonly sheets: SheetModel[] = [];
  private tables = 0;
  private pivots = 0;

  constructor(
    private readonly random: Random,
    private readonly seeds: SeedCalls,
  ) {}

  /** Takes over a workbook that `steps` build, with the sizes of its sheets. */
  static on(steps: readonly Step[], random: Random, seeds: SeedCalls): EditSequence {
    const sequence = new EditSequence(random, seeds);
    for (const step of steps) {
      sequence.steps.push(step);
      if (step.op !== "sheet") continue;
      const { name, rows, cols } = step;
      const index = sequence.sheets.length;
      sequence.sheets.push({ index, name, rows, cols, data: Math.min(rows, 20) - 1, live: true });
    }

    return sequence;
  }

  buildWorkbook(): void {
    const { random } = this;
    if (random.chance(0.15)) {
      this.steps.push({ op: "limits", dense: SMALL_DENSE_LIMIT, local: 1_000_000 });
    }

    const count = random.between(2, 4);
    for (let index = 0; index < count; index++) this.add_sheet(random.chance(0.35));
    for (const sheet of this.sheets) if (random.chance(0.5)) this.add_table(sheet);
    for (const name of NAMES) if (random.chance(0.6)) this.define_name(name);
    for (let formulas = random.between(4, 14); formulas > 0; formulas--) this.enter_formula();
    if (random.chance(0.3)) this.add_pivot();
  }

  edit(count: number): void {
    for (let left = count; left > 0; left--) this.random_edit();
  }

  private live(): SheetModel {
    return this.random.pick(this.sheets.filter(({ live }) => live));
  }

  private add_sheet(paged: boolean): void {
    const { random } = this;
    const index = this.sheets.length;
    const storage: Storage = paged ? "paged" : "dense";
    const sheet: SheetModel = {
      index,
      name: random.pick([`Sheet${index + 1}`, `Area ${index + 1}`, `D${index}x`]),
      rows: random.between(24, 48),
      cols: random.between(10, 14),
      data: random.between(6, 16),
      live: true,
    };

    this.sheets.push(sheet);
    const { name, rows, cols, data } = sheet;
    this.steps.push({ op: "sheet", name, rows, cols, storage });
    const cells = [
      Array.from({ length: DATA_COLS }, (_, col): CellInput => `Field${col + 1}`),
      ...Array.from({ length: data }, (_, row) => this.data_row(row)),
    ];

    if (paged) {
      // Every cell is loaded, or the first pages only.
      const loaded = random.chance(0.8) ? rows : 16;
      const page = Array.from({ length: loaded }, (_, row): CellInput[] =>
        Array.from({ length: cols }, (_unused, col) => cells[row]?.[col] ?? null),
      );

      this.steps.push({ op: "write", sheet: index, row: 0, col: 0, how: "page", cells: page });
      return;
    }

    const how = random.pick<WriteMethod>(["block", "columns", "sparse"]);
    this.steps.push({ op: "write", sheet: index, row: 0, col: 0, how, cells });
  }

  private data_row(row: number): CellInput[] {
    const { random } = this;
    return [
      random.pick(WORDS),
      random.chance(0.1) ? null : random.between(-5, 40),
      random.between(1, 400) / 8,
      45_000 + row * 9,
      this.literal(),
    ];
  }

  private literal(): CellInput {
    const { random } = this;
    return random.weighted<() => CellInput>([
      [6, () => random.between(-20, 100)],
      [2, () => random.next() * 10 ** random.between(-3, 6)],
      [3, () => random.pick(WORDS)],
      [1, () => random.chance(0.5)],
      [1, () => ({ e: random.between(0, 9) })],
      [2, () => null],
      [0.2, () => ({ n: "-0" })],
    ])();
  }

  private reference(from: SheetModel, kind: "cell" | "range" | "column"): string {
    const { random } = this;
    const sheet = random.chance(0.75) ? from : this.live();
    const prefix = sheet === from ? "" : `'${sheet.name}'!`;
    const col = random.between(0, Math.min(sheet.cols, DATA_COLS + 2) - 1);
    const lock = random.chance(0.2) ? "$" : "";
    if (kind === "column") return `${prefix}${lock}${columnName(col)}:${lock}${columnName(col)}`;
    const row = random.between(1, sheet.data);
    const start = `${lock}${columnName(col)}${lock}${row + 1}`;
    if (kind === "cell") return prefix + start;
    const bottom = random.between(row, sheet.data);
    const right = random.chance(0.75) ? col : Math.min(col + 1, sheet.cols - 1);
    return `${prefix}${start}:${lock}${columnName(right)}${lock}${bottom + 1}`;
  }

  /** A formula as people write them, with references into the sheets there are. */
  private formula(from: SheetModel): string {
    const { random } = this;
    const cell = () => this.reference(from, "cell");
    const range = () => this.reference(from, "range");
    const column = () => this.reference(from, "column");
    const number = () => String(random.between(1, 6));
    const other = this.live();
    const table = `T${random.between(1, Math.max(1, this.tables))}`;
    const field = `Field${random.between(1, DATA_COLS)}`;
    const forms: (() => string)[] = [
      () => `${cell()}+${cell()}*2`,
      () => `SUM(${range()})`,
      () => `SUM(${column()})`,
      () => `AVERAGE(${range()},${cell()})`,
      () => `COUNTIF(${range()},">${number()}")`,
      () => `SUMIFS(C2:C9,A2:A9,"p*",B2:B9,">0")`,
      () => `COUNTA(${column()})`,
      () => `VLOOKUP(${cell()},A1:E9,${number()},FALSE)`,
      () => `XLOOKUP(${cell()},B2:B9,C2:C9,"none")`,
      () => `INDEX(${range()},${number()})`,
      () => `MATCH(${cell()},${range()},0)`,
      () => `OFFSET(${cell()},1,0,${number()},1)`,
      () => `INDIRECT("B"&${number()})`,
      () => `INDIRECT("'${other.name}'!A1:B3")`,
      () => `IF(${cell()}>${cell()},${cell()},"no")`,
      () => `IFERROR(${cell()}/${cell()},-1)`,
      () => `SEQUENCE(${number()},2)`,
      () => `SORT(${range()})`,
      () => `UNIQUE(${range()})`,
      () => `FILTER(A2:C9,B2:B9>${number()})`,
      () => `TRANSPOSE(${range()})`,
      () => `${range()}*2`,
      () => `${range()}&"!"`,
      () => `SUM(G2#)`,
      () => `ROWS(${cell()}#)`,
      () => `SUM(Total)+Rate`,
      () => `Block`,
      () => `Pick*2`,
      () => `SUM(${table}[${field}])`,
      () => `${table}[[#Headers],[${field}]]`,
      () => `COUNTA(${table}[#All])`,
      () => `SUM('${this.sheets[0]?.name}:${other.name}'!B2:B4)`,
      () => `SUBTOTAL(9,${range()})`,
      () => `AGGREGATE(14,6,${range()},1)`,
      () => `LET(a,${range()},SUM(a)/COUNT(a))`,
      () => `BYROW(A2:C6,LAMBDA(r,COUNTA(r)))`,
      () => `MAP(${range()},LAMBDA(v,v&""))`,
      () => `SCAN(0,B2:B7,LAMBDA(a,b,a+b))`,
      () => `TEXTJOIN(",",TRUE,${range()})`,
      () => `FORMULATEXT(${cell()})`,
      () => `ROW()+COLUMN(${cell()})`,
      () => `CELL("address",${cell()})`,
      () => `GETPIVOTDATA("Sum of Field2",'${other.name}'!$I$20)`,
      () => `NOW()-${cell()}`,
      () => `(${range()},${cell()})`,
      () => `SUM(${range()} ${range()})`,
      () => this.library_call(),
    ];

    const formula = `=${random.pick(forms)()}`;
    return random.chance(0.12) ? varied(formula, random) : formula;
  }

  /** A call from the test set, reading the cells that happen to be there. */
  private library_call(): string {
    const { random } = this;
    const [name, seeds] = random.pick([...this.seeds] as [string, readonly Seed[]][]);
    const args = random.pick(seeds).args;
    const sheet = random.chance(0.5) ? undefined : this.live().name;
    return `${name}(${args.map((arg) => (sheet ? qualified(arg, `'${sheet}'`) : arg)).join(",")})`;
  }

  private enter_formula(): void {
    const { random } = this;
    const sheet = this.live();
    this.steps.push({
      op: "write",
      sheet: sheet.index,
      row: random.between(0, sheet.data + 4),
      col: random.between(DATA_COLS, sheet.cols - 1),
      how: random.pick<WriteMethod>(["cells", "cells", "sparse", "block"]),
      cells: [[{ f: this.formula(sheet) }]],
    });
  }

  private rect(sheet: SheetModel): Rect {
    const { random } = this;
    const row = random.between(0, sheet.data + 2);
    const col = random.between(0, sheet.cols - 1);

    return {
      row,
      col,
      rows: random.between(1, Math.min(4, sheet.rows - row)),
      cols: random.between(1, Math.min(3, sheet.cols - col)),
    };
  }

  private add_table(sheet: SheetModel): void {
    this.tables += 1;
    const totals = this.random.chance(0.2);
    this.steps.push({
      op: "table",
      id: `t${this.tables}`,
      name: `T${this.tables}`,
      sheet: sheet.index,
      rect: { row: 0, col: 0, rows: sheet.data + 1, cols: DATA_COLS },
      header: true,
      totals,
      columns: Array.from({ length: DATA_COLS }, (_, col) => `Field${col + 1}`),
    });
  }

  private define_name(name: string): void {
    const { random } = this;
    const sheet = this.live();
    const scope = random.chance(0.15) ? sheet.index : null;
    const target = random.chance(0.5)
      ? { sheet: sheet.index, rect: this.rect(sheet) }
      : { formula: `=${this.absolute(sheet)}` };
    this.steps.push({ op: "name", name, scope, target });
  }

  /** A name's formula: its references are absolute, and name their sheet. */
  private absolute(sheet: SheetModel): string {
    const quoted = `'${sheet.name}'!`;
    return this.random.pick([
      `${quoted}$B$2`,
      `SUM(${quoted}$B$2:$B$9)`,
      `OFFSET(${quoted}$B$2,0,0,COUNTA(${quoted}$A:$A),1)`,
      "0.25",
      "SEQUENCE(3)",
      "LAMBDA(x,x*2)",
    ]);
  }

  private add_pivot(): void {
    const { random } = this;
    const source_sheet = this.live();
    const target = this.live();
    this.pivots += 1;
    const source: PivotSource =
      this.tables > 0 && random.chance(0.4)
        ? { table: `t${random.between(1, this.tables)}` }
        : {
            range: rangeOf(source_sheet.index, {
              row: 0,
              col: 0,
              rows: source_sheet.data + 1,
              cols: DATA_COLS,
            }),
          };
    const [row_field = 0, col_field = 1] = random.shuffled([0, 1, 4]);
    const pivot: PivotDefinition = {
      id: `p${this.pivots}`,
      name: `Pivot ${this.pivots}`,
      source,
      anchor: { row: 19, col: 8 },
      rows: random.chance(0.3) ? [row_field, 3] : [row_field],
      columns: random.chance(0.4) ? [col_field] : [],
      values: [
        {
          field: random.pick([1, 2]),
          aggregation: random.pick(AGGREGATIONS),
          ...(random.chance(0.2) ? { showValuesAs: { calculation: random.pick(SHOWN_AS) } } : {}),
        },
      ],
      ...(random.chance(0.3) ? { filters: [{ field: 0, values: ["pen", "Ink", null] }] } : {}),
      ...(random.chance(0.3)
        ? { sort: [{ axis: "rows" as const, field: row_field, descending: true }] }
        : {}),
      ...(random.chance(0.3) ? { rowTotals: false } : {}),
      layout: random.pick(["compact", "outline", "tabular"] as const),
    };

    this.steps.push({ op: "pivots", sheet: target.index, pivots: [pivot] });
  }

  private resize(op: "insert" | "delete"): void {
    const { random } = this;
    const sheet = this.live();
    const axis: Axis = random.chance(0.6) ? "rows" : "cols";
    const size = axis === "rows" ? sheet.data + 6 : sheet.cols;
    const at = random.between(0, size - 1);
    const count = random.between(1, 3);
    this.steps.push({ op, axis, sheet: sheet.index, at, count });
    const change = op === "insert" ? count : -count;

    if (axis === "rows") {
      sheet.rows += change;
      if (at <= sheet.data) sheet.data = Math.max(2, sheet.data + change);
    } else sheet.cols = Math.max(DATA_COLS + 1, sheet.cols + change);
  }

  private move_axis(): void {
    const { random } = this;
    const sheet = this.live();
    const axis: Axis = random.chance(0.6) ? "rows" : "cols";
    const size = axis === "rows" ? sheet.data + 6 : sheet.cols;
    const count = random.between(1, 2);
    const from = random.between(0, size - count);
    const to = random.between(0, size - count);
    this.steps.push({ op: "moveAxis", axis, sheet: sheet.index, from, count, to });
  }

  private move_cells(): void {
    const { random } = this;
    const sheet = this.live();
    const rect = this.rect(sheet);
    const shift = random.chance(0.25);
    const target = shift || random.chance(0.75) ? sheet : this.live();
    // A shift moves along one axis of one sheet.
    const down = random.chance(0.5);
    this.steps.push({
      op: "moveCells",
      sheet: sheet.index,
      rect,
      toSheet: target.index,
      toRow: shift && !down ? rect.row : random.between(0, target.data + 4),
      toCol: shift && down ? rect.col : random.between(0, target.cols - rect.cols),
      shift,
    });
  }

  private sort(): void {
    const { random } = this;
    const sheet = this.live();
    const wide = random.chance(0.4);
    const keys = Array.from({ length: random.between(1, 2) }, () => ({
      col: random.between(0, DATA_COLS - 1),
      ascending: random.chance(0.6),
    }));

    const cols = wide ? sheet.cols : DATA_COLS;
    this.steps.push({
      op: "sort",
      sheet: sheet.index,
      rect: { row: 1, col: 0, rows: Math.max(1, sheet.data), cols },
      keys,
    });
  }

  /** A formula that only shows a cell of any sheet. */
  private link(): string {
    return `='${this.live().name.replaceAll("'", "''")}'!B${this.random.between(2, 7)}`;
  }

  private write_values(): void {
    const { random } = this;
    const sheet = this.live();
    const { row, col, rows, cols } = this.rect(sheet);
    const cells = Array.from({ length: rows }, () =>
      Array.from({ length: cols }, (): CellInput => {
        if (random.chance(0.12)) return { f: this.formula(sheet) };
        if (random.chance(0.03)) return { f: this.link() };
        return this.literal();
      }),
    );

    const how = random.pick<WriteMethod>(["cells", "block", "columns", "sparse"]);
    const style = random.chance(0.1) ? { style: random.between(1, 4) } : {};
    this.steps.push({ op: "write", sheet: sheet.index, row, col, how, cells, ...style });
  }

  /** Puts a value where an array spills, or takes it away again. */
  private block_spill(): void {
    const { random } = this;
    const sheet = this.live();
    const row = random.between(0, 6);
    const col = random.between(DATA_COLS, sheet.cols - 1);
    const at = { op: "write" as const, sheet: sheet.index, how: "cells" as const };
    this.steps.push({ ...at, row, col, cells: [[{ f: `=SEQUENCE(${random.between(2, 5)})` }]] });
    this.steps.push({
      ...at,
      row: row + 1,
      col,
      cells: [[random.pick<CellInput>([1, "x", { f: "=1" }])]],
    });

    if (random.chance(0.7)) this.steps.push({ ...at, row: row + 1, col, cells: [[null]] });
  }

  private query(): void {
    const { random } = this;
    const { index: sheet, data, cols } = this.live();
    const col = random.between(0, DATA_COLS - 1);
    const row = random.between(0, data);
    this.steps.push({
      op: "query",
      query: random.pick([
        {
          kind: "search",
          sheet,
          text: random.pick(["p", "1", "*n", "=S"]),
          whole: random.chance(0.3),
          formulas: random.chance(0.4),
        },
        { kind: "filter", sheet, col, criterion: random.pick([">5", "=p*", "<>12", "<=20"]) },
        { kind: "order", sheet, cols: [col, 1], ascending: [0, 1] },
        { kind: "distinct", sheet, col },
        { kind: "aggregate", sheet, col, operation: random.between(0, 4) },
        { kind: "region", sheet, row, col },
        {
          kind: "edge",
          sheet,
          row,
          col: random.between(0, cols - 1),
          down: random.pick([1, -1]),
          right: 0,
        },
      ]),
    });
  }

  private hide_rows(): void {
    const { random } = this;
    const { index: sheet, rows, data } = this.live();
    const first = random.between(1, data);
    const manual = random.chance(0.7) ? [first, Math.min(first + 2, rows - 1)] : [];
    const kept = random.chance(0.4)
      ? Array.from({ length: rows }, (_, row) => row).filter((row) => row % 3 !== 1)
      : null;
    this.steps.push({ op: "hide", sheet, manual, kept });
  }

  private remove_sheet(): void {
    const { random } = this;
    const live = this.sheets.filter((sheet) => sheet.live);
    const removed = this.sheets.filter((sheet) => !sheet.live);

    if (removed.length > 0 && random.chance(0.7)) {
      const sheet = random.pick(removed);
      sheet.live = true;
      this.steps.push({ op: "restoreSheet", sheet: sheet.index });
    } else if (live.length > 1) {
      const sheet = random.pick(live);
      this.steps.push({ op: "removeSheet", sheet: sheet.index });
      if (random.chance(0.4)) this.steps.push({ op: "undo" });
      else sheet.live = false;
    }
  }

  private random_edit(): void {
    const { random } = this;
    const sheet = this.live();
    random.weighted<() => void>([
      [14, () => this.write_values()],
      [12, () => this.enter_formula()],
      [
        5,
        () =>
          this.steps.push({
            op: "clear",
            sheet: sheet.index,
            rect: this.rect(sheet),
            contents: true,
            style: random.chance(0.5),
          }),
      ],
      [9, () => this.resize("insert")],
      [9, () => this.resize("delete")],
      [6, () => this.move_axis()],
      [7, () => this.move_cells()],
      [6, () => this.sort()],
      [5, () => this.remove_sheet()],
      [2, () => this.rename_sheet(sheet)],
      [
        2,
        () =>
          this.steps.push({
            op: "orderSheets",
            order: random.shuffled(this.sheets.map(({ index }) => index)),
          }),
      ],
      [1, () => this.add_sheet(random.chance(0.35))],
      [6, () => this.block_spill()],
      [3, () => this.define_name(random.pick(NAMES))],
      [1, () => this.steps.push({ op: "removeName", name: random.pick(NAMES), scope: null })],
      [2, () => this.add_table(sheet)],
      [
        1,
        () =>
          this.steps.push({
            op: "removeTable",
            id: `t${random.between(1, Math.max(1, this.tables))}`,
          }),
      ],
      [2, () => this.add_pivot()],
      [3, () => this.hide_rows()],
      [
        2,
        () =>
          this.steps.push({
            op: "blockers",
            sheet: sheet.index,
            bounds: random.chance(0.5) ? [2, 6, 4, 7] : [],
          }),
      ],
      [
        1,
        () =>
          this.steps.push({
            op: "iterate",
            enabled: random.chance(0.5),
            iterations: 20,
            change: 0.001,
          }),
      ],
      [1, () => this.steps.push({ op: "tick", serial: 46_000 + random.between(0, 900) / 4 })],
      [2, () => this.steps.push({ op: "acknowledge" })],
      [1, () => this.steps.push({ op: "transfer" })],
      [6, () => this.query()],
      [14, () => this.undo_and_redo()],
    ])();
  }

  private rename_sheet(sheet: SheetModel): void {
    sheet.name = this.random.pick([
      `New ${sheet.index}`,
      `Q${sheet.index}`,
      `O'Neil ${sheet.index}`,
    ]);
    // A formula written later names the sheet in quotes, where an apostrophe is doubled.
    this.steps.push({ op: "renameSheet", sheet: sheet.index, name: sheet.name });
    sheet.name = sheet.name.replaceAll("'", "''");
  }

  private undo_and_redo(): void {
    const count = this.random.between(1, 3);
    for (let index = 0; index < count; index++) this.steps.push({ op: "undo" });
    const again = this.random.between(0, count);
    for (let index = 0; index < again; index++) this.steps.push({ op: "redo" });
  }
}

export function editCase(seeds: SeedCalls, random: Random, id: string): EngineCase {
  const sequence = new EditSequence(random, seeds);
  sequence.buildWorkbook();
  sequence.edit(random.between(12, 36));
  return { id, family: "edit", steps: sequence.steps };
}

/** Edits at the sheet's last row and column, on a sheet of Excel's full size. */
export function edgeCase(random: Random, id: string): EngineCase {
  const last = LAST_ROW - 1;
  const write = (row: number, col: number, input: CellInput): Step => ({
    op: "write",
    sheet: 0,
    row,
    col,
    how: "cells",
    cells: [[input]],
  });

  const at = random.between(0, 6);
  return {
    id,
    family: "edit",
    steps: [
      { op: "sheet", name: "Edge", rows: LAST_ROW, cols: 8, storage: "paged" },
      write(last, 0, 7),
      write(0, 1, { f: "=SUM(A:A)" }),
      write(1, 1, { f: `=SUM(A${LAST_ROW - 4}:A${LAST_ROW})` }),
      write(last - 1, 2, { f: `=SEQUENCE(${random.between(1, 4)})` }),
      write(2, 1, { f: `=COUNTA(A${at + 1}:${cellName(last, 3)})` }),
      { op: "insert", axis: "rows", sheet: 0, at, count: 1 },
      { op: "undo" },
      { op: "delete", axis: "rows", sheet: 0, at, count: random.between(1, 3) },
      { op: "undo" },
      { op: "redo" },
      { op: "moveAxis", axis: "rows", sheet: 0, from: 0, count: 2, to: 9 },
      { op: "undo" },
    ],
  };
}
