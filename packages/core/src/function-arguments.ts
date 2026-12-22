// The text side of Function Arguments: one call of a formula, taken apart into
// its arguments and put together again. No DOM, so it is tested on its own.

import { argumentOf, callArguments, callParts, type FormulaToken } from "./formula-analysis.js";
import { numberedBefore } from "./functions/signature.js";
import type { FormulaArgumentMetadata, FormulaFunctionMetadata } from "./functions/types.js";

/** Arguments Excel allows in one call. */
const MAX_ARGUMENTS = 255;
/** Fields shown of an argument that repeats, before any is filled, as in Excel. */
const FIRST_REPEATS = 2;

/** One call of a formula and the text around it. */
export interface EditedCall {
  /** The formula up to and including the call's `(`. */
  readonly before: string;
  /** The text between the call's commas, spaces and line breaks included. */
  readonly args: readonly string[];
  /** The formula from the call's `)` on. */
  readonly after: string;
}

/** An argument's name, numbered when it repeats (`number2`, `criteria_range1`), and what it is. */
export interface ArgumentMeaning {
  readonly name: string;
  readonly description: string | undefined;
}

/** What one field of Function Arguments stands for. */
export interface ArgumentField {
  readonly name: string;
  /** Whether the call needs it. */
  readonly required: boolean;
  /** One entry, or two when the field can also hold the function's last argument. */
  readonly meanings: readonly ArgumentMeaning[];
  readonly metadata: FormulaArgumentMetadata;
}

/** `text` with a `)` added for each parenthesis still open at its end. */
export function closeCalls(text: string, tokens: readonly FormulaToken[]): string {
  let open = 0;
  for (const token of tokens) {
    if (token.kind !== "paren") continue;
    const char = text.charAt(token.from);
    if (char === "(") open += 1;
    else if (char === ")") open -= 1;
  }

  return text + ")".repeat(Math.max(0, open));
}

/** The call whose name starts at `from`; null when none does. */
export function readCall(
  text: string,
  tokens: readonly FormulaToken[],
  from: number,
): EditedCall | null {
  const name_index = tokens.findIndex((token) => token.kind === "function" && token.from === from);
  const parts = name_index < 0 ? null : callParts(text, tokens, name_index);
  const start = parts?.starts[0];
  if (parts === null || start === undefined) return null;

  return {
    before: text.slice(0, start),
    args: callArguments(text, parts),
    after: text.slice(parts.end),
  };
}

export function callText({ before, args, after }: EditedCall): string {
  return `${before}${args.join(",")}${after}`;
}

/** Where an argument stands in the formula, and the commas it needs first when the call lacks it. */
export interface ArgumentSpan {
  readonly from: number;
  readonly to: number;
  readonly commas: string;
}

/** Where argument `index` stands in the formula, without the spaces around it; behind the last one when the call lacks it. */
export function argumentSpan(call: EditedCall, index: number): ArgumentSpan {
  const lacking = index - call.args.length + 1;
  if (lacking > 0) {
    const end = call.before.length + call.args.join(",").length;
    return { from: end, to: end, commas: ",".repeat(lacking) };
  }

  let start = call.before.length;
  for (const argument of call.args.slice(0, index)) start += argument.length + 1;

  const raw = call.args[index] ?? "";
  const from = start + (raw.length - raw.trimStart().length);
  return { from, to: from + raw.trim().length, commas: "" };
}

/** `call` with argument `index` as `value`; arguments the call lacks before it are added empty. */
export function withArgument(call: EditedCall, index: number, value: string): EditedCall {
  const args = [...call.args];
  while (args.length <= index) args.push("");
  args[index] = value;
  return { ...call, args };
}

/**
 * `call` without the empty arguments at its end, except the first `kept`. An
 * empty argument the user wrote stays: `=VLOOKUP(A1,B:C,2,)` asks for an
 * exact match, `=VLOOKUP(A1,B:C,2)` for the next smaller value.
 */
export function withoutEmptyEnd(call: EditedCall, kept: number): EditedCall {
  const args = [...call.args];
  while (args.length > Math.max(1, kept) && args.at(-1)?.trim() === "") args.pop();
  return { ...call, args };
}

function repeated_names({ name, paired }: FormulaArgumentMetadata): string[] {
  return paired === true ? name.split(", ") : [name];
}

/** `text` with no-break spaces that keep `0 = exact` and `* and ?` from splitting at a line's end. */
function unbroken(text: string | undefined): string | undefined {
  return text?.replaceAll(" = ", "\u00A0=\u00A0").replaceAll(/ (?=[*?])/g, "\u00A0");
}

/**
 * What argument `index` of a call of `fn` is. After an argument that repeats,
 * the same place can hold the function's last one, such as the calculation of
 * `LET`; then both are listed.
 */
export function argumentMeanings(fn: FormulaFunctionMetadata, index: number): ArgumentMeaning[] {
  const metadata = argumentOf(fn, index);
  if (metadata === undefined) return [];

  const repeating = fn.arguments.findIndex((argument) => argument.repeating === true);
  if (repeating < 0 || index < repeating) {
    return [{ name: metadata.name, description: unbroken(metadata.description) }];
  }

  const names = repeated_names(metadata);
  const at = index - repeating;
  const part = at % names.length;
  const name = names[part] ?? metadata.name;
  const number = numberedBefore(fn, metadata) + Math.floor(at / names.length) + 1;
  const meaning = {
    name: `${name}${number}`,
    description: unbroken(part === 0 ? metadata.description : metadata.pairDescription),
  };

  const last = fn.arguments[repeating + 1];
  const can_be_last = part === 0 && (at > 0 || metadata.optional === true);
  if (last === undefined || !can_be_last) return [meaning];
  return [meaning, { name: last.name, description: unbroken(last.description) }];
}

/**
 * The fields for a call of `fn` that has `filled` arguments: each argument
 * the function takes, and for one that repeats, those filled and one more.
 */
export function argumentFields(fn: FormulaFunctionMetadata, filled: number): ArgumentField[] {
  const repeating = fn.arguments.findIndex((argument) => argument.repeating === true);
  const repeated = fn.arguments[repeating];
  let count = fn.arguments.length;
  let first_optional = count;
  if (repeated !== undefined) {
    const step = repeated_names(repeated).length;
    const repeats = Math.max(FIRST_REPEATS, filled - repeating + 1);
    count = Math.min(MAX_ARGUMENTS, repeating + Math.ceil(repeats / step) * step);
    first_optional = repeating + step;
  }

  const fields: ArgumentField[] = [];
  for (let index = 0; index < count; index++) {
    const metadata = argumentOf(fn, index);
    const meanings = argumentMeanings(fn, index);
    const [meaning] = meanings;
    if (metadata === undefined || meaning === undefined) break;

    const required = index < first_optional && metadata.optional !== true;
    fields.push({ name: meaning.name, required, meanings, metadata });
  }

  return fields;
}
