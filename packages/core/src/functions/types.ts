import type { CellAddress } from "../types/coordinates.js";

/** A single value passed to or returned from a custom function. */
export type FormulaScalar = number | string | boolean | null;

/** The errors a custom function can return, as Excel's custom functions can. */
export type FormulaFunctionErrorCode =
  | "#NULL!"
  | "#DIV/0!"
  | "#VALUE!"
  | "#REF!"
  | "#NAME?"
  | "#NUM!"
  | "#N/A";

/** An error result, such as `{ kind: "error", error: "#N/A" }` for a lookup that found nothing. */
export interface FormulaFunctionError {
  readonly kind: "error";
  readonly error: FormulaFunctionErrorCode;
}

/** What a custom function returns: a single value, `null` for an empty result, or an error. */
export type FormulaResult = FormulaScalar | FormulaFunctionError;

/**
 * Ranges use row-major nested arrays; a one-cell range arrives as its value,
 * and an empty range as null. A single-value expression arrives as that value.
 */
export type FormulaArgument = FormulaScalar | readonly (readonly FormulaScalar[])[];

/** One value an argument takes, as Excel's Formula AutoComplete lists it: `FALSE` - `Exact match`. */
export interface FormulaArgumentChoice {
  /** The value as it is typed in the formula, such as `FALSE`, `-1` or `"address"`. */
  readonly value: string;
  /** What the value means, such as `Exact match`. */
  readonly description: string;
}

/** Argument documentation used by built-in and custom functions. Types are descriptive, not coercion rules. */
export interface FormulaArgumentMetadata {
  /** Argument name shown in formula help, such as `region`. */
  readonly name: string;
  /**
   * One short sentence for formula help and Function Arguments: what the
   * argument is, and what happens without it when it is optional.
   */
  readonly description?: string;
  /** Kinds of value the argument takes, such as `["number", "range"]`; shown in help only. */
  readonly types: readonly string[];
  /** Whether the argument can be left out. */
  readonly optional?: boolean;
  /** Whether the argument can be given any number of times, like `SUM`'s values. */
  readonly repeating?: boolean;
  /**
   * Whether the entry stands for two arguments that repeat together, like
   * `SUMIFS`'s `criteria_range, criteria`. Set on built-in functions.
   */
  readonly paired?: boolean;
  /**
   * As `description`, for the second argument of each pair, such as
   * `SUMIFS`'s `criteria`. Set on built-in functions.
   */
  readonly pairDescription?: string;
  /**
   * Whether Excel refuses a formula that gives the argument a value, such as
   * `1` or `{1,2}`, instead of a reference, as for `COUNTIF`'s `range`;
   * `"first"` for the first argument of each pair. Set on built-in functions.
   */
  readonly refusesValues?: true | "first";
  /**
   * The values the argument takes. Formula help lists them when the cursor
   * reaches the argument, as Excel does for `VLOOKUP`'s `range_lookup`.
   */
  readonly choices?: readonly FormulaArgumentChoice[];
}

/** One description format for built-in and custom functions. */
export interface FormulaFunctionMetadata {
  /** Function name as typed in formulas, such as `TAXRATE`. */
  readonly name: string;
  /** One sentence for formula help: what the function returns. */
  readonly description: string;
  /**
   * The category Insert Function lists the function in, such as `Financial`.
   * Functions without one are listed under Custom.
   */
  readonly category?: string;
  /** The arguments, in call order. */
  readonly arguments: readonly FormulaArgumentMetadata[];
  /** Kind of value returned, such as `"number"`; shown in help only. */
  readonly returnKind: string;
  /** Example formulas for help, such as `=TAXRATE("EU")`. */
  readonly examples?: readonly string[];
  /** Whether the function's result can change at every recalculation, like `NOW`. */
  readonly volatile?: boolean;
}

/**
 * A custom function. It returns its result, or a promise of it for a value that
 * arrives later, such as a server lookup: the formula shows `#BUSY!` until the
 * promise settles. Any other result, a thrown error or a rejected promise
 * shows `#VALUE!`.
 */
export type FormulaFunction = (
  ...arguments_: readonly FormulaArgument[]
) => FormulaResult | PromiseLike<FormulaResult>;

/** The call of a cancelable custom function (`cancelable: true`). */
export interface FormulaFunctionCall {
  /**
   * Aborted when no formula waits for the result any more: the cell that
   * asked was edited, cleared or recalculated with other arguments, or the
   * store was disposed.
   */
  readonly signal: AbortSignal;
  /** The cell whose formula asked first; `null` for a formula no cell holds. */
  readonly cell: CellAddress | null;
}

/** A cancelable custom function: the call comes first, then the formula's arguments. */
export type CancelableFormulaFunction = (
  call: FormulaFunctionCall,
  ...arguments_: readonly FormulaArgument[]
) => FormulaResult | PromiseLike<FormulaResult>;

/** A built-in function's metadata, with what formula entry checks of its calls. */
export interface BuiltInFunctionMetadata extends FormulaFunctionMetadata {
  /** Excel enters a call with any number of arguments, as for an add-in function such as `EUROCONVERT`. */
  readonly anyArgumentCount?: true;
}

/** Compact generated rows keep repeated descriptions and signatures out of the lazy chunk. */
export interface BuiltInFunctionTable {
  readonly families: readonly string[];
  readonly profiles: readonly {
    readonly arguments: readonly Omit<
      FormulaArgumentMetadata,
      "name" | "description" | "pairDescription"
    >[];
    readonly returnKind: string;
  }[];
  /** Excel's argument names, one list per distinct naming of a profile's arguments. */
  readonly argumentNames: readonly (readonly string[])[];
  /** What the arguments mean, each text once. */
  readonly argumentTexts: readonly string[];
  /**
   * Each row holds the name, family index, signature index, engine/volatility
   * flags, argument names index, summary and the index of each argument's
   * text, two for a pair.
   */
  readonly functions: readonly (readonly [
    name: string,
    family: number,
    profile: number,
    flags: number,
    argumentNames: number,
    summary: string,
    argumentTexts: readonly (readonly [text: number, pairText?: number])[],
  ])[];
}
