import { caseFormulas } from "./findings.js";
import {
  ARGUMENT_SHAPES,
  type ArgumentShape,
  argumentShape,
  formulaNodes,
  parseFormula,
} from "./formula-tree.js";
import type { Step, StepOp } from "./types.js";

/** Every step the driver knows, so the report can name the ones a run never took. */
const STEP_OPS: Record<Exclude<StepOp, "part">, true> = {
  limits: true,
  sheet: true,
  write: true,
  fill: true,
  rules: true,
  clear: true,
  insert: true,
  delete: true,
  moveAxis: true,
  moveCells: true,
  sort: true,
  removeSheet: true,
  restoreSheet: true,
  renameSheet: true,
  orderSheets: true,
  name: true,
  removeName: true,
  table: true,
  removeTable: true,
  pivots: true,
  model: true,
  links: true,
  hide: true,
  blockers: true,
  iterate: true,
  undo: true,
  redo: true,
  tick: true,
  acknowledge: true,
  transfer: true,
  query: true,
  preview: true,
  text: true,
};

export interface CoverageSummary {
  steps: Record<string, number>;
  stepsNeverTaken: string[];
  formulas: number;
  /** Formulas whose text the tool could not take apart, so their arguments are not counted. */
  formulasNotRead: number;
  functions: Record<string, { calls: number; shapes: ArgumentShape[]; missing: ArgumentShape[] }>;
  functionsNeverCalled: string[];
  /** Pairs of functions with one directly inside the other. */
  nestedPairs: number;
  shapes: Record<string, number>;
  methodsNeverCalled: string[];
}

/** Counts what the steps that ran in both builds contained. */
export class Coverage {
  private readonly steps = new Map<StepOp, number>();
  private readonly functions = new Map<string, { calls: number; shapes: Set<ArgumentShape> }>();
  private readonly shapes = new Map<ArgumentShape, number>();
  private readonly pairs = new Set<string>();
  private readonly seen = new Set<string>();
  private readonly methods = new Set<string>();
  private formulas = 0;
  private not_read = 0;

  addCalled(methods: readonly string[]): void {
    for (const method of methods) this.methods.add(method);
  }

  addSteps(steps: readonly Step[]): void {
    for (const { op } of steps) this.steps.set(op, (this.steps.get(op) ?? 0) + 1);
    for (const formula of caseFormulas(steps.filter(({ op }) => op !== "text"))) {
      this.formulas += 1;
      if (this.seen.has(formula)) continue;
      this.seen.add(formula);
      this.add_formula(formula);
    }
  }

  private add_formula(formula: string): void {
    const tree = parseFormula(formula);
    if (!tree) {
      this.not_read += 1;
      return;
    }

    for (const node of formulaNodes(tree)) {
      if (node.name === "") continue;
      const used = this.functions.get(node.name) ?? { calls: 0, shapes: new Set() };
      used.calls += 1;

      for (const child of node.children) {
        const shape = argumentShape(formula, child);
        used.shapes.add(shape);
        this.shapes.set(shape, (this.shapes.get(shape) ?? 0) + 1);
        if (child.name !== "") this.pairs.add(`${node.name}(${child.name}`);
      }

      this.functions.set(node.name, used);
    }
  }

  summary(functions: readonly string[], methods: readonly string[]): CoverageSummary {
    const known = new Set(functions);
    return {
      steps: Object.fromEntries([...this.steps].sort((a, b) => b[1] - a[1])),
      stepsNeverTaken: Object.keys(STEP_OPS).filter((op) => !this.steps.has(op as StepOp)),
      formulas: this.formulas,
      formulasNotRead: this.not_read,
      functions: Object.fromEntries(
        [...this.functions]
          .filter(([name]) => known.has(name))
          .sort(([a], [b]) => a.localeCompare(b))
          .map(([name, { calls, shapes }]) => [
            name,
            {
              calls,
              shapes: ARGUMENT_SHAPES.filter((shape) => shapes.has(shape)),
              missing: ARGUMENT_SHAPES.filter((shape) => !shapes.has(shape)),
            },
          ]),
      ),
      functionsNeverCalled: functions.filter((name) => !this.functions.has(name)),
      nestedPairs: this.pairs.size,
      shapes: Object.fromEntries([...this.shapes].sort((a, b) => b[1] - a[1])),
      methodsNeverCalled: methods.filter((method) => !this.methods.has(method)),
    };
  }
}
