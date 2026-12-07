// What formula help reads from the engine: the tokens of a formula and its
// first syntax error. Both come from the engine's own lexer and parser
// (`formulaTokens` and `checkFormulaSyntax`, packages/wasm/src/formula_tokens.rs),
// so formula help cannot disagree with the engine about the syntax. This file
// adds only what needs function metadata: the calls, their argument counts,
// and the names the active engine and the store do not know.

import { getEngine } from "./engine.js";
import { ENGINE_KINDS, type RawKind, TOKEN_FIELDS } from "./formula-token-kinds.js";
import type { FormulaArgumentMetadata, FormulaFunctionMetadata } from "./functions/types.js";

/** A problem in a formula, with the span of text it marks. */
export interface FormulaDiagnostic {
  /** UTF-16 offset in the formula text where the marked span starts. */
  readonly from: number;
  /** UTF-16 offset where the marked span ends, not included. */
  readonly to: number;
  /** A readable explanation of the problem. */
  readonly message: string;
  /**
   * The formula ends before it is complete (a missing `)` or value at the end).
   * Editors can hold these back while the caret is at the end of the text.
   */
  readonly incomplete: boolean;
}

/** One token of the engine's lexer, with its text. Offsets are UTF-16 indices. */
export interface RawToken {
  readonly kind: RawKind;
  readonly from: number;
  readonly to: number;
  readonly text: string;
}

/** Names the engine reads as Excel's future-function prefixes, not as unknown names. */
const FUTURE_FUNCTION_PREFIX = "_XL";

/** The engine's tokens of `text`; a leading `=` is not a token. */
export function formulaTokens(text: string): RawToken[] {
  const packed = getEngine().formulaTokens(text);
  const tokens: RawToken[] = [];

  for (let at = 0; at + TOKEN_FIELDS <= packed.length; at += TOKEN_FIELDS) {
    const kind = ENGINE_KINDS[packed[at] ?? ENGINE_KINDS.length];
    const from = packed[at + 1] ?? 0;
    const to = packed[at + 2] ?? from;
    if (kind === undefined) throw new Error(`Sheetwrite: unknown formula token kind ${packed[at]}`);

    tokens.push({ kind, from, to, text: text.slice(from, to) });
  }

  return tokens;
}

/** The engine parser's first error in `text`, or null when it reads the whole formula. */
export function syntaxError(text: string): FormulaDiagnostic | null {
  const error = getEngine().checkFormulaSyntax(text);
  if (error === undefined) return null;

  try {
    return {
      from: error.from,
      to: error.to,
      message: error.message,
      incomplete: error.incomplete,
    };
  } finally {
    error.free();
  }
}

/** Token kinds that leave the formula's last value unwritten, so a `)` cannot end it. */
const OPEN_ENDED: ReadonlySet<RawKind> = new Set(["op", "colon", "bang", "comma", "semicolon"]);

/**
 * The formula Excel's Enter stores for `text`: `text` when it parses, or
 * `text` with the closing parentheses added when only they are missing at
 * the end. Otherwise the first problem Excel refuses the formula for: a
 * syntax error, a call of a known function with the wrong number of
 * arguments, or a value where an argument must be a reference
 * (`=COUNTIF(1,">0")`). Excel stores nothing and says "There's a problem
 * with this formula". Without `functions`, argument counts are not checked.
 */
export function formulaEntry(
  text: string,
  functions: ReadonlyMap<string, FormulaFunctionMetadata> = NO_FUNCTIONS,
): string | FormulaDiagnostic {
  const entry = parsed_entry(text);
  if (typeof entry !== "string") return entry;

  const refused = call_problems(formulaTokens(entry), functions).find((problem) => problem.refused);
  return refused === undefined ? entry : refused.diagnostic;
}

const NO_FUNCTIONS: ReadonlyMap<string, FormulaFunctionMetadata> = new Map();

/** `text`, or `text` with its missing closing parentheses, when it parses; else its syntax error. */
function parsed_entry(text: string): string | FormulaDiagnostic {
  const error = syntaxError(text);
  if (error === null) return text;
  if (!error.incomplete) return error;

  const tokens = formulaTokens(text);
  let open = 0;
  for (const token of tokens) {
    if (token.kind === "lparen") open += 1;
    else if (token.kind === "rparen") open -= 1;
  }
  const last = tokens.at(-1);
  if (open <= 0 || last === undefined || OPEN_ENDED.has(last.kind)) return error;

  const closed = `${text.trimEnd()}${")".repeat(open)}`;
  return syntaxError(closed) === null ? closed : error;
}

/** A function call: its name token, and its arguments once its `)` is read. */
interface CallSpan {
  readonly name: RawToken;
  /** Index of the call's `(` in the tokens. */
  readonly open: number;
  /** Commas at the call's own depth. */
  commas: number;
  /** Whether a token stands between `(` and the first comma or `)`. */
  empty: boolean;
  closed: boolean;
}

/** An open `(` or `{`: a call, or a group that is not a call. */
type Frame = { readonly call: CallSpan | null };

/** Whether the token at `index` is a name that a `(` follows: a function call. */
export function isCallName(tokens: readonly RawToken[], index: number): boolean {
  return tokens[index]?.kind === "ident" && tokens[index + 1]?.kind === "lparen";
}

/**
 * The calls among `tokens` that end at or before `until`, and the calls still
 * open there, innermost last. A `(` after a name opens a call; any other `(`
 * and `{` open a group, whose commas separate union areas or array values.
 */
export function scanCalls(
  tokens: readonly RawToken[],
  until = Number.POSITIVE_INFINITY,
): { calls: CallSpan[]; open: CallSpan[] } {
  const calls: CallSpan[] = [];
  const frames: Frame[] = [];

  for (let index = 0; index < tokens.length; index++) {
    const token = tokens[index];
    if (token === undefined || token.to > until) break;

    const top = frames.at(-1);
    if (top?.call?.empty === true && token.kind !== "rparen") top.call.empty = false;

    const name = tokens[index - 1];
    if (token.kind === "lparen" && name !== undefined && isCallName(tokens, index - 1)) {
      const call: CallSpan = { name, open: index, commas: 0, empty: true, closed: false };
      calls.push(call);
      frames.push({ call });
    } else if (token.kind === "lparen" || token.kind === "lbrace") {
      frames.push({ call: null });
    } else if (token.kind === "rparen" || token.kind === "rbrace") {
      const closed = frames.pop()?.call;
      if (closed) closed.closed = true;
    } else if (token.kind === "comma" && top?.call) {
      top.call.commas += 1;
    }
  }

  const open = frames.flatMap((frame) => (frame.call === null ? [] : [frame.call]));
  return { calls, open };
}

/** Minimum and maximum argument counts that a function's argument metadata allows. */
function arity(args: readonly FormulaArgumentMetadata[]): { min: number; max: number } {
  let min = 0;
  for (const argument of args) {
    if (argument.optional !== true) min += 1;
  }

  const repeats = args.some((argument) => argument.repeating === true);
  return { min, max: repeats ? Number.POSITIVE_INFINITY : args.length };
}

function argument_word(count: number): string {
  return count === 1 ? "argument" : "arguments";
}

function mark(token: RawToken, message: string): FormulaDiagnostic {
  return { from: token.from, to: token.to, message, incomplete: false };
}

/**
 * The arguments that must be references, by function and argument index.
 * Excel refuses a formula that gives one of them a value, such as
 * `=COUNTIF(1/0,">1")`, `=ROW(1)` or `=OFFSET(1,0,0)`.
 */
const REFERENCE_ARGUMENTS: Readonly<Record<string, (index: number) => boolean>> = {
  COUNTIF: (index) => index === 0,
  SUMIF: (index) => index === 0 || index === 2,
  AVERAGEIF: (index) => index === 0 || index === 2,
  COUNTIFS: (index) => index % 2 === 0,
  SUMIFS: (index) => index === 0 || index % 2 === 1,
  AVERAGEIFS: (index) => index === 0 || index % 2 === 1,
  MAXIFS: (index) => index === 0 || index % 2 === 1,
  MINIFS: (index) => index === 0 || index % 2 === 1,
  COUNTBLANK: (index) => index === 0,
  ROW: (index) => index === 0,
  COLUMN: (index) => index === 0,
  AREAS: (index) => index === 0,
  OFFSET: (index) => index === 0,
};

/** Token kinds a value written in the formula is made of; a reference needs a name, a cell or a call. */
const VALUE_KINDS: ReadonlySet<RawKind> = new Set([
  "num",
  "str",
  "bool",
  "error",
  "op",
  "lparen",
  "rparen",
  "lbrace",
  "rbrace",
  "comma",
  "semicolon",
]);

/** The tokens of each argument of the call whose `(` is at `open`. */
function call_arguments(tokens: readonly RawToken[], open: number): RawToken[][] {
  const args: RawToken[][] = [];
  let current: RawToken[] = [];
  let depth = 0;
  for (const token of tokens.slice(open + 1)) {
    if (token.kind === "lparen" || token.kind === "lbrace") depth += 1;
    if (token.kind === "rparen" || token.kind === "rbrace") {
      if (depth === 0) break;
      depth -= 1;
    }
    if (token.kind === "comma" && depth === 0) {
      args.push(current);
      current = [];
    } else {
      current.push(token);
    }
  }
  args.push(current);
  return args;
}

/** A problem with one call, and whether Excel refuses the formula for it at entry. */
interface CallProblem {
  readonly diagnostic: FormulaDiagnostic;
  readonly refused: boolean;
}

/**
 * Unknown functions, wrong argument counts and values where a reference must
 * be. A called name that the formula also uses bare is a LET or LAMBDA
 * parameter, so it is not unknown. An argument count is checked only after
 * the call's `)`, so a call that is still being typed is not short of
 * arguments, and only for a function in `functions`. Excel refuses the last
 * two at entry; an unknown name is stored and shows #NAME?.
 */
function call_problems(
  tokens: readonly RawToken[],
  functions: ReadonlyMap<string, FormulaFunctionMetadata>,
): CallProblem[] {
  const bare_names = new Set(
    tokens
      .filter((token, index) => token.kind === "ident" && !isCallName(tokens, index))
      .map((token) => token.text.toUpperCase()),
  );
  const problems: CallProblem[] = [];

  for (const call of scanCalls(tokens).calls) {
    const key = call.name.text.toUpperCase();
    const takes_reference = REFERENCE_ARGUMENTS[key];
    if (call.closed && takes_reference !== undefined) {
      const value = call_arguments(tokens, call.open).find(
        (arg, index) =>
          takes_reference(index) &&
          arg.length > 0 &&
          arg.every((token) => VALUE_KINDS.has(token.kind)),
      );
      const first = value?.[0];
      const last = value?.at(-1);
      if (first !== undefined && last !== undefined) {
        problems.push({
          diagnostic: {
            from: first.from,
            to: last.to,
            message: `${key} needs a reference here, such as A1:A10, not a value.`,
            incomplete: false,
          },
          refused: true,
        });
      }
    }

    const fn = functions.get(key);
    if (fn === undefined) {
      if (functions.size > 0 && !bare_names.has(key) && !key.startsWith(FUTURE_FUNCTION_PREFIX)) {
        problems.push({
          diagnostic: mark(call.name, `${key} is not a known function. The cell shows #NAME?.`),
          refused: false,
        });
      }
      continue;
    }
    if (!call.closed) continue;

    const count = call.empty ? 0 : call.commas + 1;
    const { min, max } = arity(fn.arguments);
    if (count < min) {
      problems.push({
        diagnostic: mark(call.name, `${key} needs at least ${min} ${argument_word(min)}.`),
        refused: true,
      });
    } else if (count > max) {
      problems.push({
        diagnostic: mark(call.name, `${key} takes at most ${max} ${argument_word(max)}.`),
        refused: true,
      });
    }
  }

  return problems;
}

/**
 * Unknown functions, wrong argument counts and values where a reference must
 * be, as formula help marks them (see `call_problems`). Without `functions`,
 * only the reference arguments are checked.
 */
export function checkCalls(
  tokens: readonly RawToken[],
  functions: ReadonlyMap<string, FormulaFunctionMetadata>,
): FormulaDiagnostic[] {
  return call_problems(tokens, functions).map((problem) => problem.diagnostic);
}
