import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { AsyncCalls } from "./async-calls.js";
import type {
  CancelableFormulaFunction,
  FormulaArgument,
  FormulaFunction,
  FormulaFunctionErrorCode,
  FormulaScalar,
} from "./types.js";

/** Cell kinds in the flat argument buffers; `crates/engine/src/calculate/custom.rs` writes the same codes. */
const KIND_NUMBER = 1;
const KIND_TEXT = 2;
const KIND_BOOLEAN = 3;

/**
 * The result for `#VALUE!`. Every result is a string whose first letter tags
 * its type (`n`, `s`, `b`, `e`); `e` and an error code is that error, and an
 * absent result is an empty cell.
 */
const VALUE_ERROR = "e";

/** The row the engine passes for a formula that no cell holds. */
const NO_ORIGIN = 0xffffffff;

/** The errors a host function may return; the engine reads the same list. */
const RESULT_ERRORS: Record<FormulaFunctionErrorCode, true> = {
  "#NULL!": true,
  "#DIV/0!": true,
  "#VALUE!": true,
  "#REF!": true,
  "#NAME?": true,
  "#NUM!": true,
  "#N/A": true,
};

/**
 * What the engine calls: every argument in flat buffers, then the sheet
 * handle, row and column of the calling formula, as documented on the
 * `HostCallback` import in `crates/engine/src/calculate/custom.rs`. The buffers are
 * views into engine memory, so they are read before the host function runs.
 */
export type HostCall = (
  shapes: Uint32Array,
  kinds: Uint8Array,
  numbers: Float64Array,
  text: string,
  textEnds: Uint32Array,
  sheet: number,
  row: number,
  col: number,
) => string | undefined;

function decode_arguments(
  shapes: Uint32Array,
  kinds: Uint8Array,
  numbers: Float64Array,
  text: string,
  text_ends: Uint32Array,
): FormulaArgument[] {
  const values: FormulaArgument[] = [];
  let cell = 0;
  let text_index = 0;

  const next_scalar = (): FormulaScalar => {
    const kind = kinds[cell];
    const number = numbers[cell] ?? 0;
    cell += 1;
    if (kind === KIND_NUMBER) return number;
    if (kind === KIND_BOOLEAN) return number !== 0;
    if (kind !== KIND_TEXT) return null;

    const start = text_index === 0 ? 0 : (text_ends[text_index - 1] ?? 0);
    const end = text_ends[text_index] ?? start;
    text_index += 1;
    return text.slice(start, end);
  };

  for (let shape = 0; shape + 1 < shapes.length; shape += 2) {
    const row_count = shapes[shape] ?? 0;
    const col_count = shapes[shape + 1] ?? 0;

    // One cell reads as its scalar, so `F(A1)` and `F(1)` receive the same value.
    if (row_count <= 1 && col_count <= 1) {
      values.push(row_count * col_count === 0 ? null : next_scalar());
      continue;
    }

    const rows: FormulaScalar[][] = [];
    for (let row = 0; row < row_count; row += 1) {
      rows.push(Array.from({ length: col_count }, next_scalar));
    }
    values.push(rows);
  }

  return values;
}

/** A scalar or an error result has a tag; any other value becomes `#VALUE!`. */
function encode_result(result: unknown): string | undefined {
  if (result === null || result === undefined) return undefined;
  if (typeof result === "number") return `n${result}`;
  if (typeof result === "string") return `s${result}`;
  if (typeof result === "boolean") return result ? "b1" : "b0";
  if (typeof result === "object" && "kind" in result && result.kind === "error") {
    const error = "error" in result ? result.error : undefined;
    if (typeof error === "string" && Object.hasOwn(RESULT_ERRORS, error)) return `e${error}`;
  }

  return VALUE_ERROR;
}

function is_promise_like(value: unknown): value is PromiseLike<unknown> {
  return (
    typeof value === "object" &&
    value !== null &&
    "then" in value &&
    typeof value.then === "function"
  );
}

/** One host function as the engine calls it. */
export type HostImplementation =
  | { readonly cancelable: false; readonly run: FormulaFunction }
  | { readonly cancelable: true; readonly run: CancelableFormulaFunction };

/** What a wrapped host function needs besides its implementation. */
export interface HostCallContext {
  /** Upper-case function name. */
  readonly name: string;
  readonly volatile: boolean;
  /** The async calls of the store. */
  readonly calls: AsyncCalls;
  /** The sheet ID of an engine sheet handle. */
  readonly sheetId: (handle: number) => SheetId | undefined;
  /** Brackets each call, so that the store can refuse use while it runs. */
  readonly onCall: (running: boolean) => void;
}

/**
 * Wraps a host function for the engine. A JavaScript exception must not cross
 * into the engine, because it would unwind through the busy engine store and
 * leave it unable to be freed, so a thrown error becomes `#VALUE!` here.
 *
 * A function that once returned a promise is async: later calls with the same
 * arguments read its result, or `#BUSY!` while it runs, without calling the
 * host again (see {@link AsyncCalls}).
 */
export function hostCall(implementation: HostImplementation, context: HostCallContext): HostCall {
  const { name, volatile, calls } = context;
  let is_async = false;
  const cell_at = (sheet: number, row: number, col: number): CellAddress | null => {
    const sheet_id = row === NO_ORIGIN ? undefined : context.sheetId(sheet);
    return sheet_id === undefined ? null : { sheet: sheet_id, row, col };
  };

  return (shapes, kinds, numbers, text, text_ends, sheet, row, col) => {
    context.onCall(true);
    try {
      const values = decode_arguments(shapes, kinds, numbers, text, text_ends);
      // A plain synchronous function never needs its cell, so it allocates none.
      let cell = is_async || implementation.cancelable ? cell_at(sheet, row, col) : null;
      // Calls of every function of the store share one table, so the key names the function.
      let key: string | undefined;
      if (is_async) {
        key = `${name}${JSON.stringify(values)}`;
        const known = calls.lookup(key, volatile, cell);
        if (known !== null) return known.result;
      }

      // Only a cancelable function sees the signal before it returns.
      let controller: AbortController | undefined;
      let result: unknown;
      if (implementation.cancelable) {
        controller = new AbortController();
        result = implementation.run({ signal: controller.signal, cell }, ...values);
      } else {
        result = implementation.run(...values);
      }
      if (!is_promise_like(result)) return encode_result(result);

      cell ??= cell_at(sheet, row, col);
      is_async = true;
      return calls.start(
        key ?? `${name}${JSON.stringify(values)}`,
        { name, volatile, controller: controller ?? new AbortController() },
        result,
        cell,
        encode_result,
      );
    } catch {
      // The documented result of a failing host function; the formula shows it.
      return VALUE_ERROR;
    } finally {
      context.onCall(false);
    }
  };
}
