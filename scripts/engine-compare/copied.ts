import { columnName } from "./observe.js";
import type { Random } from "./random.js";
import type { CellInput, ConditionalRule, EngineCase, Rect, Step } from "./types.js";

const DATA_ROWS = 12;
const DATA_COLS = 5;
const FILL_COLS = { first: 6, last: 11 };
const ROWS = 32;
const COLS = 18;
const LAST_ROW = 1_048_576;
const LAST_COL = 16_384;
const FIELDS = ["Item", "Units", "Price", "Day", "Note"];
const WORDS = ["pen", "Ink 12", "pad", "a-7", "", "north"];
const PREFIXES = ["", "", "", "", "Main!", "Other!", "'Third sheet'!", "Main:Other!", "Gone!"];

/** Names whose references are relative to the cell that uses them, written as for A1. */
const RELATIVE_NAMES: Record<string, string> = {
  Beside: "=Main!B1*2",
  Above: `=Main!A${LAST_ROW}`,
  Before: '=Main!XFD1&""',
  Around: `=SUM(Main!XFD${LAST_ROW}:B2)`,
  Near: "=LET(near,Main!A2,near+Main!$B$2)",
  Scale: "=LAMBDA(value,value*Main!$C$3+Main!A1)",
};

type Part = (cell: () => string, range: () => string) => string;

/** One form for each kind of node in a formula's tree, plus calls that hold them. */
const FORMS: readonly Part[] = [
  (c) => `${c()}+${c()}*2`,
  (c) => `-${c()}`,
  (c) => `+${c()}%`,
  (c) => `${c()}&"x"&${c()}`,
  (c) => `${c()}>=${c()}`,
  (c) => `{1,2;3,4}*${c()}`,
  (c, r) => `SUM(${r()})`,
  (c, r) => `SUM((${r()},${r()}))`,
  (c, r) => `SUM(${r()} ${r()})`,
  (c, r) => `SUM(${c()}:${r()})`,
  (c, r) => `SUM(INDEX(${r()},1):${c()})`,
  (c) => `IF(${c()}>${c()},,${c()})`,
  (c, r) => `IFERROR(VLOOKUP(${c()},${r()},1,FALSE),#N/A)`,
  (c) => `ROW(${c()})+COLUMN()+COLUMN(${c()})`,
  (c) => `OFFSET(${c()},1,1)`,
  (c) => `SUM(${c()}#)`,
  (c, r) => `@${r()}`,
  (c) => `LET(x,${c()},x+x*${c()})`,
  (c, r) => `LET(x,${c()},y,${r()},SUM(y)+x)`,
  (c, r) => `LET(a,${r()},b,LET(c,${c()},c+1),SUM(a)*b)`,
  (c) => `LET(x,${c()},LET(x,x+${c()},x*2))`,
  (c) => `LET(f,LAMBDA(z,z+${c()}),f(${c()}))`,
  (c) => `LAMBDA(v,w,v+w+${c()})(${c()},${c()})`,
  (c, r) => `SUM(MAP(${r()},LAMBDA(v,IFERROR(v*${c()},0))))`,
  (c, r) => `REDUCE(${c()},${r()},LAMBDA(a,b,a&b&${c()}))`,
  (c, r) => `SUM(BYROW(${r()},LAMBDA(r,COUNT(r)+${c()})))`,
  (c) => `REGEXTEST(${c()},"[0-9]+")`,
  (c) => `REGEXREPLACE(${c()},"[a-z]",${c()})`,
  (c) => `Beside+${c()}`,
  (c) => `Above&${c()}`,
  () => "Before",
  () => "Around",
  (c) => `Near*${c()}`,
  (c) => `Scale(${c()})`,
  (c) => `NOSUCHFUNCTION(${c()})`,
  (c) => `Unnamed+${c()}`,
  (c) => `SUM(Sales[Units])+${c()}`,
  (c) => `Sales[@Units]*${c()}`,
  (c) => `SUM(Sales[[#All],[Units]:[Price]],${c()})`,
  (c) => `GETPIVOTDATA("Units",${c()})`,
  (c) => `INDIRECT("B"&ROW())+${c()}`,
  (c) => `CELL("address",${c()})`,
];

class CopiedFormulas {
  readonly steps: Step[] = [];
  readonly formulas: string[] = [];

  constructor(private readonly random: Random) {}

  build(): void {
    const { random } = this;
    for (const name of ["Main", "Other", "Third sheet"]) {
      this.steps.push({
        op: "sheet",
        name,
        rows: ROWS,
        cols: COLS,
        storage: random.chance(0.3) ? "paged" : "dense",
      });
    }

    for (const sheet of [0, 1, 2]) {
      this.steps.push({ op: "write", sheet, row: 0, col: 0, how: "page", cells: this.values() });
    }

    this.steps.push({
      op: "table",
      id: "t1",
      name: "Sales",
      sheet: random.between(0, 1),
      rect: { row: 0, col: 0, rows: DATA_ROWS + 1, cols: DATA_COLS },
      header: true,
      totals: false,
      columns: FIELDS,
    });

    for (const [name, formula] of Object.entries(RELATIVE_NAMES)) {
      this.steps.push({ op: "name", name, scope: null, target: { formula } });
    }

    for (let fills = random.between(2, 4); fills > 0; fills--) this.fill();
    this.set_rules();
  }

  edit(count: number): void {
    const { random } = this;
    for (let left = count; left > 0; left--) {
      const sheet = random.between(0, 2);
      const axis = random.chance(0.6) ? "rows" : "cols";
      const at = random.between(0, axis === "rows" ? DATA_ROWS + 4 : FILL_COLS.last);
      random.weighted<() => void>([
        [5, () => this.fill()],
        [3, () => this.set_rules()],
        [4, () => this.steps.push({ op: "insert", axis, sheet, at, count: random.between(1, 3) })],
        [4, () => this.steps.push({ op: "delete", axis, sheet, at, count: random.between(1, 2) })],
        [
          2,
          () =>
            this.steps.push({
              op: "moveAxis",
              axis,
              sheet,
              from: at,
              count: 1,
              to: random.between(0, 8),
            }),
        ],
        [2, () => this.move_cells(sheet)],
        [3, () => this.sort(sheet)],
        [1, () => this.steps.push({ op: "removeSheet", sheet }, { op: "undo" })],
        [
          1,
          () =>
            this.steps.push({
              op: "renameSheet",
              sheet: 1,
              name: random.pick(["Other", "It's 2", "R1C1"]),
            }),
        ],
        [1, () => this.steps.push({ op: "transfer" })],
        [5, () => this.steps.push({ op: "undo" })],
        [3, () => this.steps.push({ op: "redo" })],
      ])();
    }

    this.steps.push({ op: "text", formulas: this.formulas });
  }

  private values(): CellInput[][] {
    const { random } = this;
    return Array.from({ length: ROWS }, (_, row) =>
      Array.from({ length: COLS }, (_unused, col): CellInput => {
        if (row > DATA_ROWS || col >= DATA_COLS) return null;
        if (row === 0) return FIELDS[col] ?? null;
        if (col === 0 || col === 4) return random.pick(WORDS);
        return random.chance(0.1) ? null : random.between(-9, 40) / 4;
      }),
    );
  }

  /** `$` on each coordinate by chance; near the cell, or by the sheet's last row or column. */
  private corner(row: number, col: number): string {
    const { random } = this;
    const lock = () => (random.chance(0.25) ? "$" : "");
    return `${lock()}${columnName(col)}${lock()}${row + 1}`;
  }

  private cell(): string {
    const { random } = this;
    const prefix = random.pick(PREFIXES);

    if (random.chance(0.04)) {
      return prefix + this.corner(LAST_ROW - random.between(1, 6), LAST_COL - random.between(1, 4));
    }

    return prefix + this.corner(random.between(0, DATA_ROWS), random.between(0, DATA_COLS - 1));
  }

  private range(): string {
    const { random } = this;
    const prefix = random.pick(PREFIXES);
    const col = random.between(0, DATA_COLS - 2);
    const lock = () => (random.chance(0.25) ? "$" : "");
    if (random.chance(0.1))
      return `${prefix}${lock()}${columnName(col)}:${lock()}${columnName(col + 1)}`;
    const row = random.between(0, DATA_ROWS - 3);
    if (random.chance(0.08)) return `${prefix}${lock()}${row + 1}:${lock()}${row + 2}`;
    const start = this.corner(row, col);
    const end = this.corner(row + random.between(0, 3), col + random.between(0, 1));
    return `${prefix}${start}:${end}`;
  }

  private expression(depth: number): string {
    const { random } = this;
    const nested = () =>
      depth > 0 && random.chance(0.3) ? `(${this.expression(depth - 1)})` : this.cell();
    return random.pick(FORMS)(nested, () => this.range());
  }

  private formula(): string {
    const formula = `=${this.expression(2)}`;
    this.formulas.push(formula);
    return formula;
  }

  private rect(rows: number): Rect {
    const { random } = this;
    const col = random.between(FILL_COLS.first, FILL_COLS.last);
    return { row: random.between(0, 6), col, rows, cols: random.between(1, 3) };
  }

  private fill(): void {
    const { random } = this;
    const rect = this.rect(random.between(2, 10));
    // Written for another cell than the first, so some references move up or left, past the edge.
    const elsewhere = random.chance(0.4);
    this.steps.push({
      op: "fill",
      sheet: random.between(0, 2),
      row: elsewhere ? random.between(0, 12) : rect.row,
      col: elsewhere ? random.between(4, 12) : rect.col,
      formula: this.formula(),
      rect,
      how: random.pick(["cells", "block", "columns", "sparse"] as const),
    });
  }

  private set_rules(): void {
    const { random } = this;
    const rules = Array.from({ length: random.between(2, 5) }, (): ConditionalRule => {
      const rows = random.between(3, 12);
      const area = {
        row: random.between(0, 6),
        col: random.between(0, 6),
        rows,
        cols: random.between(2, 6),
      };

      const kind = random.weighted([
        [8, "formula"],
        [1, "greater"],
        [1, "duplicate"],
      ] as const);
      const formula = random.chance(0.5) ? `${this.formula()}>1` : this.formula();
      const conditions = {
        formula: { formula },
        greater: { cellValue: { greater: random.between(0, 6) } },
        duplicate: { is: "duplicate" },
      } as const;

      return {
        condition: conditions[kind],
        stop: random.chance(0.15),
        areas: random.chance(0.3)
          ? [
              area,
              // Below the first one: the areas of a format never overlap.
              { row: 20, col: random.between(0, 10), rows: 4, cols: 3 },
              { row: 26, col: 0, rows: 3, cols: 2 },
            ]
          : [area],
      };
    });

    this.steps.push({ op: "rules", sheet: random.between(0, 2), rules });
  }

  private move_cells(sheet: number): void {
    const { random } = this;
    this.steps.push({
      op: "moveCells",
      sheet,
      rect: {
        row: random.between(1, 8),
        col: random.between(0, 10),
        rows: random.between(1, 3),
        cols: 2,
      },
      toSheet: random.chance(0.7) ? sheet : random.between(0, 2),
      toRow: random.between(0, 20),
      toCol: random.between(0, 14),
      shift: false,
    });
  }

  private sort(sheet: number): void {
    const { random } = this;
    this.steps.push({
      op: "sort",
      sheet,
      rect: { row: 1, col: 0, rows: DATA_ROWS, cols: random.pick([DATA_COLS, FILL_COLS.last + 3]) },
      keys: [{ col: random.between(1, 3), ascending: random.chance(0.5) }],
    });
  }
}

/** Formulas copied across cells, in relative names and in conditional-format rules, then edited. */
export function copiedCase(random: Random, id: string): EngineCase {
  const copied = new CopiedFormulas(random);
  copied.build();
  copied.edit(random.between(4, 12));
  return { id, family: "copied", steps: copied.steps };
}
