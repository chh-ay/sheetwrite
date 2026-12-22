/**
 * The structure of a formula's text: enough to swap an argument, take a
 * formula apart and say what kind of argument a function was given. It is
 * not a check of the formula; text it cannot follow gives no tree.
 */
export interface FormulaNode {
  kind: "call" | "group" | "chain" | "atom";
  /** The upper-case function name of a call; empty for a call of a LAMBDA value. */
  name: string;
  children: FormulaNode[];
  start: number;
  end: number;
}

const OPERATORS = ["<>", "<=", ">=", "+", "-", "*", "/", "^", "&", "=", "<", ">", ":"];
const WORD = /[\p{L}\p{N}_.$!?\\#]/u;

/** Text whose structure the reader does not follow. */
class UnreadableFormula extends Error {}

class Reader {
  at = 0;

  constructor(readonly text: string) {}

  private get char(): string {
    return this.text[this.at] ?? "";
  }

  private skip_space(): void {
    while (this.char === " " || this.char === "\n") this.at += 1;
  }

  /** Operands joined by operators, up to a comma or a closing bracket. */
  chain(): FormulaNode {
    this.skip_space();
    const start = this.at;
    const operands: FormulaNode[] = [];
    if (",)}".includes(this.char)) return atom(start, start);

    for (;;) {
      operands.push(this.operand());
      this.skip_space();
      const operator = OPERATORS.find((symbol) => this.text.startsWith(symbol, this.at));
      if (operator === undefined) break;
      this.at += operator.length;
    }

    const [only] = operands;
    if (operands.length === 1 && only) return only;
    return { kind: "chain", name: "", children: operands, start, end: this.at };
  }

  private operand(): FormulaNode {
    this.skip_space();
    const start = this.at;
    while (this.char !== "" && "+-@".includes(this.char)) this.at += 1;
    let node = this.primary();
    while (this.char === "%" || this.char === "#") this.at += 1;
    if (node.end !== this.at) node = atom(start, this.at);
    // A sign belongs to the operand, so removing the operand removes it.
    if (node.start !== start) {
      node = node.kind === "atom" ? atom(start, this.at) : wrap(node, start, this.at);
    }

    return node;
  }

  private primary(): FormulaNode {
    const start = this.at;
    if (this.char === "(") return this.called(this.arguments(start, "", "group"));

    if (this.char === "{") {
      this.skip_until("}");
      return atom(start, this.at);
    }

    if (this.char === '"') {
      this.skip_quoted('"');
      return atom(start, this.at);
    }
    while (this.char !== "") {
      if (this.char === "'") this.skip_quoted("'");
      else if (this.char === "[") this.skip_brackets();
      else if (WORD.test(this.char)) this.at += 1;
      else if ((this.char === "+" || this.char === "-") && this.in_exponent(start)) this.at += 1;
      else if (this.char === "/" && /^#(?:DIV|N)$/.test(this.text.slice(start, this.at))) {
        this.at += 1;
      } else break;
    }

    if (this.at === start) throw new UnreadableFormula(`no operand at ${start}`);
    if (this.char !== "(") return atom(start, this.at);
    const name = this.text.slice(start, this.at).toUpperCase();
    return this.called(this.arguments(start, name, "call"));
  }

  /** `LAMBDA(…)(…)`: a value called with arguments. */
  private called(callee: FormulaNode): FormulaNode {
    let node = callee;
    while (this.char === "(") {
      const call = this.arguments(node.start, "", "call");
      node = { ...call, children: [node, ...call.children] };
    }

    return node;
  }

  private arguments(start: number, name: string, kind: "call" | "group"): FormulaNode {
    this.at += 1;
    const children: FormulaNode[] = [];
    this.skip_space();

    if (this.char !== ")") {
      children.push(this.chain());
      while (this.char === ",") {
        this.at += 1;
        children.push(this.chain());
      }
    }

    if (this.char !== ")") throw new UnreadableFormula(`no closing bracket at ${this.at}`);
    this.at += 1;
    return { kind, name, children, start, end: this.at };
  }

  private in_exponent(start: number): boolean {
    return /^[\d.]+E$/i.test(this.text.slice(start, this.at));
  }

  private skip_quoted(quote: string): void {
    this.at += 1;
    this.skip_until(quote);

    while (this.char === quote) {
      this.at += 1;
      this.skip_until(quote);
    }
  }

  private skip_until(end: string): void {
    const found = this.text.indexOf(end, this.at);
    if (found === -1) throw new UnreadableFormula(`no ${end} after ${this.at}`);
    this.at = found + 1;
  }

  private skip_brackets(): void {
    let depth = 0;
    do {
      if (this.char === "") throw new UnreadableFormula("no closing bracket");
      if (this.char === "[") depth += 1;
      if (this.char === "]") depth -= 1;
      this.at += 1;
    } while (depth > 0);
  }
}

function atom(start: number, end: number): FormulaNode {
  return { kind: "atom", name: "", children: [], start, end };
}

function wrap(node: FormulaNode, start: number, end: number): FormulaNode {
  return { kind: "chain", name: "", children: [node], start, end };
}

/** The tree of a formula with its leading `=`, or undefined when the text has another form. */
export function parseFormula(formula: string): FormulaNode | undefined {
  const reader = new Reader(formula);
  reader.at = 1;

  try {
    const tree = reader.chain();
    return reader.at === formula.length ? tree : undefined;
  } catch (error) {
    if (error instanceof UnreadableFormula) return undefined;
    throw error;
  }
}

export function* formulaNodes(node: FormulaNode): Generator<FormulaNode> {
  yield node;
  for (const child of node.children) yield* formulaNodes(child);
}

/** `text` with the characters from `start` to `end` replaced. */
export function splice(text: string, start: number, end: number, replacement: string): string {
  return text.slice(0, start) + replacement + text.slice(end);
}

const NUMBER = /^[+-]*(?:\d+\.?\d*|\.\d+)(?:E[+-]?\d+)?%*$/i;
const CELL = /^\$?[A-Z]{1,3}\$?\d+$/i;
const COLUMN = /^\$?[A-Z]{1,3}$/i;
const ROW = /^\$?\d+$/;
const ERROR = /^#[A-Z_/0?!]+$/i;
/** Functions whose array has a size only the calculation knows. */
const RUN_TIME_SIZED = new Set([
  "CHOOSECOLS",
  "CHOOSEROWS",
  "DROP",
  "EXPAND",
  "FILTER",
  "HSTACK",
  "INDIRECT",
  "MAKEARRAY",
  "OFFSET",
  "RANDARRAY",
  "SEQUENCE",
  "SORT",
  "SORTBY",
  "TAKE",
  "TEXTSPLIT",
  "TOCOL",
  "TOROW",
  "UNIQUE",
  "VSTACK",
  "WRAPCOLS",
  "WRAPROWS",
]);

export const ARGUMENT_SHAPES = [
  "omitted",
  "number",
  "text",
  "logical",
  "error",
  "cell",
  "range",
  "whole column",
  "whole row",
  "other sheet",
  "3-D",
  "array constant",
  "run-time array",
  "spill reference",
  "name",
  "table",
  "union",
  "LET",
  "LAMBDA",
  "call",
  "expression",
] as const;
export type ArgumentShape = (typeof ARGUMENT_SHAPES)[number];

function reference_shape(text: string): ArgumentShape | undefined {
  const mark = text.lastIndexOf("!");
  const area = text.slice(mark + 1);
  if (mark !== -1 && text.slice(0, mark).includes(":")) return "3-D";
  const [first = "", second] = area.split(":");
  const shape = CELL.test(first)
    ? second === undefined
      ? "cell"
      : "range"
    : second !== undefined && COLUMN.test(first)
      ? "whole column"
      : second !== undefined && ROW.test(first)
        ? "whole row"
        : undefined;
  if (shape === undefined || mark === -1) return shape;
  return shape === "cell" || shape === "range" ? "other sheet" : shape;
}

/** What kind of argument `node` is, as the coverage report counts them. */
export function argumentShape(formula: string, node: FormulaNode): ArgumentShape {
  const text = formula.slice(node.start, node.end).trim();
  if (text === "") return "omitted";
  if (NUMBER.test(text)) return "number";
  if (/^(?:TRUE|FALSE)$/i.test(text)) return "logical";
  if (ERROR.test(text)) return "error";
  if (/^"[^"]*(?:""[^"]*)*"$/.test(text)) return "text";
  if (text.startsWith("{")) return "array constant";
  if (node.kind === "group") return node.children.length > 1 ? "union" : "expression";

  if (node.kind === "call") {
    if (node.name === "LET" || node.name === "LAMBDA") return node.name;
    return RUN_TIME_SIZED.has(node.name) ? "run-time array" : "call";
  }

  if (/[^"]#$/.test(text)) return "spill reference";
  const reference = reference_shape(text);
  if (reference) return reference;
  if (text.includes("[")) return "table";
  return /^[\p{L}_\\][\p{L}\p{N}_.\\]*$/u.test(text) ? "name" : "expression";
}
