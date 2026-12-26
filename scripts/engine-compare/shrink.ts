import { sheetIndex } from "./definitions.js";
import { formulaNodes, parseFormula, splice } from "./formula-tree.js";
import type { CellInput, Step } from "./types.js";

/** Whether a smaller version of a case still shows the same thing. */
export type StillShows = (steps: Step[]) => Promise<boolean>;

/** The tries one case may take; a case that needs more is kept as far as it got. */
const TRY_LIMIT = 600;
const SIMPLE_FORMULA_PARTS = ["1", "0", '"a"', "A1", "TRUE"];

type WriteStep = Extract<Step, { op: "write" }>;
type FillStep = Extract<Step, { op: "fill" }>;
type RulesStep = Extract<Step, { op: "rules" }>;

class Shrinker {
  private tries = 0;

  constructor(
    public steps: Step[],
    private readonly shows: StillShows,
  ) {}

  get exhausted(): boolean {
    return this.tries >= TRY_LIMIT;
  }

  private async keep(steps: Step[]): Promise<boolean> {
    if (this.exhausted) return false;
    this.tries += 1;
    if (!(await this.shows(steps))) return false;
    this.steps = steps;
    return true;
  }

  /** Drops runs of steps, long runs first, while the case still shows the difference. */
  async drop_steps(): Promise<boolean> {
    let changed = false;
    for (let size = Math.ceil(this.steps.length / 2); size >= 1; size = Math.floor(size / 2)) {
      for (let at = this.steps.length - size; at >= 0; at -= size) {
        // Later steps name a sheet by its position, so `drop_sheets` removes sheets.
        const kept = this.steps.filter(
          ({ op }, index) => index < at || index >= at + size || op === "sheet",
        );

        if (kept.length < this.steps.length && (await this.keep(kept))) changed = true;
      }
    }

    return changed;
  }

  async drop_sheets(): Promise<boolean> {
    let changed = false;
    const count = this.steps.filter(({ op }) => op === "sheet").length;

    for (let sheet = count - 1; sheet >= 0; sheet--) {
      if (await this.keep(without_sheet(this.steps, sheet))) changed = true;
    }

    return changed;
  }

  private async replace(index: number, step: Step): Promise<boolean> {
    return this.keep(this.steps.with(index, step));
  }

  async shrink_steps(): Promise<boolean> {
    let changed = false;
    for (let index = 0; index < this.steps.length; index++) {
      const step = this.steps[index];
      if (step?.op === "write") changed = (await this.shrink_write(index)) || changed;
      else if (step?.op === "text" && step.formulas.length > 1) {
        for (const formula of step.formulas) {
          if (await this.replace(index, { op: "text", formulas: [formula] })) {
            changed = true;
            break;
          }
        }
      } else if (step?.op === "sheet" && step.storage === "paged") {
        changed = (await this.replace(index, { ...step, storage: "dense" })) || changed;
      } else if (step?.op === "fill") {
        changed = (await this.shrink_fill(index, step)) || changed;
      } else if (step?.op === "rules" && step.rules.length > 0) {
        changed = (await this.shrink_rules(index, step)) || changed;
      } else if (step && "count" in step && step.count > 1) {
        changed = (await this.replace(index, { ...step, count: 1 })) || changed;
      }
    }

    return changed;
  }

  private async shrink_fill(index: number, step: FillStep): Promise<boolean> {
    const { rect } = step;
    let changed = false;
    let smallest = step;
    const smaller = [
      { ...rect, rows: 1, cols: 1 },
      { ...rect, rows: 1 },
      { ...rect, cols: 1 },
    ].filter(({ rows, cols }) => rows < rect.rows || cols < rect.cols);

    for (const candidate of smaller) {
      if (!(await this.replace(index, { ...step, rect: candidate }))) continue;
      smallest = { ...step, rect: candidate };
      changed = true;
      break;
    }

    const formula = await this.shorten(step.formula, (shorter) =>
      this.replace(index, { ...smallest, formula: shorter }),
    );

    return formula !== step.formula || changed;
  }

  private async shrink_rules(index: number, step: RulesStep): Promise<boolean> {
    let { rules } = step;
    let changed = false;

    for (let at = rules.length - 1; at >= 0; at--) {
      const fewer = rules.toSpliced(at, 1);
      const rule = rules[at];

      if (rules.length > 1 && (await this.replace(index, { ...step, rules: fewer }))) {
        rules = fewer;
        changed = true;
      } else if (rule && "formula" in rule.condition) {
        const written = rule.condition.formula;
        const with_formula = (formula: string) =>
          rules.with(at, { ...rule, condition: { formula } });
        const formula = await this.shorten(written, (shorter) =>
          this.replace(index, { ...step, rules: with_formula(shorter) }),
        );

        if (formula === written) continue;
        rules = with_formula(formula);
        changed = true;
      }
    }

    return changed;
  }

  private write_at(index: number): WriteStep {
    const step = this.steps[index];
    if (step?.op !== "write") throw new Error("not a write");
    return step;
  }

  private async shrink_write(index: number): Promise<boolean> {
    let changed = false;
    for (let size = Math.ceil(this.write_at(index).cells.length / 2); size >= 1;) {
      let dropped = false;
      const { cells } = this.write_at(index);

      if (cells.length > size) {
        const end = { ...this.write_at(index), cells: cells.slice(0, cells.length - size) };
        dropped = await this.replace(index, end);
      }

      changed ||= dropped;
      if (!dropped) size = Math.floor(size / 2);
    }

    const width = this.write_at(index).cells[0]?.length ?? 0;
    for (let cols = width - 1; cols >= 1; cols--) {
      const step = this.write_at(index);
      const cells = step.cells.map((row) => row.slice(0, cols));
      if (!(await this.replace(index, { ...step, cells }))) break;
      changed = true;
    }

    return (await this.shrink_cells(index)) || changed;
  }

  /** Empties runs of cells, long runs first, then makes the formulas that stay shorter. */
  private async shrink_cells(index: number): Promise<boolean> {
    let changed = false;
    const filled = this.write_at(index).cells.flatMap((inputs, row) =>
      inputs.flatMap((input, col) => (input === null ? [] : [`${row},${col}`])),
    );

    for (let size = Math.ceil(filled.length / 2); size > 1; size = Math.floor(size / 2)) {
      for (let at = 0; at < filled.length; at += size) {
        const emptied = new Set(filled.slice(at, at + size));
        const step = this.write_at(index);
        const cells = step.cells.map((inputs, row) =>
          inputs.map((input, col) => (emptied.has(`${row},${col}`) ? null : input)),
        );

        if (await this.replace(index, { ...step, cells })) changed = true;
      }
    }

    const { cells } = this.write_at(index);
    for (const [row, inputs] of cells.entries()) {
      for (let col = 0; col < inputs.length; col++) {
        const input = this.write_at(index).cells[row]?.[col] ?? null;
        if (input === null) continue;
        if (await this.set_cell(index, row, col, null)) changed = true;
        else if (typeof input === "object" && "f" in input) {
          changed = (await this.shrink_formula(index, row, col, input.f)) || changed;
        }
      }
    }

    return changed;
  }

  private set_cell(index: number, row: number, col: number, input: CellInput): Promise<boolean> {
    const step = this.write_at(index);
    const inputs = step.cells[row] ?? [];
    return this.replace(index, { ...step, cells: step.cells.with(row, inputs.with(col, input)) });
  }

  private async shrink_formula(
    index: number,
    row: number,
    col: number,
    formula: string,
  ): Promise<boolean> {
    const shorter = await this.shorten(formula, (f) => this.set_cell(index, row, col, { f }));
    return shorter !== formula;
  }

  private async shorten(
    formula: string,
    enter: (shorter: string) => Promise<boolean>,
  ): Promise<string> {
    for (const candidate of smaller_formulas(formula)) {
      if (this.exhausted) return formula;
      if (await enter(candidate)) return this.shorten(candidate, enter);
    }

    return formula;
  }
}

/** The sheets a step reads or writes by position, apart from the ones its cells refer to. */
function named_sheets(step: Step): (number | null)[] {
  const target = step.op === "name" && "sheet" in step.target ? [step.target.sheet] : [];
  return [
    ...target,
    ...("sheet" in step ? [step.sheet] : []),
    ...("toSheet" in step ? [step.toSheet] : []),
    ...("scope" in step ? [step.scope] : []),
    ...("query" in step ? [step.query.sheet] : []),
  ];
}

/** `steps` without the `gone`th sheet and what names it, and with the later sheets renumbered. */
function without_sheet(steps: readonly Step[], gone: number): Step[] {
  const id = `s${gone}`;
  const moved = (sheet: number): number => (sheet > gone ? sheet - 1 : sheet);
  let sheets = -1;

  return steps.flatMap((step): Step[] => {
    if (step.op === "sheet") {
      sheets += 1;
      return sheets === gone ? [] : [step];
    }

    if (named_sheets(step).includes(gone)) return [];
    if (step.op === "pivots" && JSON.stringify(step.pivots).includes(`"${id}"`)) return [];

    return [
      JSON.parse(JSON.stringify(step), (key, value: unknown) => {
        if (typeof value === "number" && ["sheet", "toSheet", "scope"].includes(key)) {
          return moved(value);
        }

        if (key === "sheet" && typeof value === "string") return `s${moved(sheetIndex(value))}`;
        if (key === "order" && Array.isArray(value)) {
          return value.filter((sheet) => sheet !== gone).map(moved);
        }

        return value;
      }) as Step,
    ];
  });
}

/** Simpler formulas made from `formula`: a part in place of the whole, and shorter parts. */
function* smaller_formulas(formula: string): Generator<string> {
  const tree = parseFormula(formula);
  if (!tree) return;
  const nodes = [...formulaNodes(tree)];

  for (const { start, end } of nodes.slice(1)) {
    if (end > start) yield `=${formula.slice(start, end).trim()}`;
  }

  for (const node of nodes) {
    const last = node.children.at(-1);
    if (node.kind === "call" && last && node.children.length > 1) {
      const before = node.children.at(-2);
      yield splice(formula, before?.end ?? last.start, last.end, "");
    }

    for (const child of node.children) {
      if (child.end > child.start) {
        yield splice(formula, node.start, node.end, formula.slice(child.start, child.end).trim());
      }
    }
  }

  for (const { start, end } of nodes) {
    const text = formula.slice(start, end);
    for (const part of SIMPLE_FORMULA_PARTS) {
      // Only a shorter text, or the next simpler one of the same length, so this ends.
      const rank = SIMPLE_FORMULA_PARTS.indexOf(text);

      if (part.length < text.length || (rank > SIMPLE_FORMULA_PARTS.indexOf(part) && rank !== -1)) {
        yield splice(formula, start, end, part);
      }
    }
  }
}

/** The smallest version of `steps` found that still shows the same thing. */
export async function shrinkCase(steps: Step[], shows: StillShows): Promise<Step[]> {
  const shrinker = new Shrinker(steps, shows);
  for (let changed = true; changed && !shrinker.exhausted;) {
    changed = await shrinker.drop_steps();
    changed = (await shrinker.drop_sheets()) || changed;
    changed = (await shrinker.shrink_steps()) || changed;
  }

  return shrinker.steps;
}
