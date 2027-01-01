/*
 * GETPIVOTDATA over a PivotTable on the data model. Excel names the value,
 * the fields and the items of such a pivot by their model names
 * (`"[Measures].[Total]"`, `"[Products].[Category]"`,
 * `"[Products].[Category].&[Fruit]"`) and shows #REF! for captions; the
 * Sheetwrite engine names them by caption, field name and item. Export
 * spells a call whose pivot it writes over the model in model names, and
 * import spells it back, so the formula reads the same cell in both.
 */

import { parseCellReference } from "../cell-reference.js";

/** A value of a model pivot: its model measure and the names GETPIVOTDATA knows it by. */
export interface PivotFormulaValue {
  /** The model measure the value shows, `[Measures].[name]` without brackets. */
  readonly measure: string;
  /** The caption the pivot shows; Sheetwrite also takes the source column name of a summary. */
  readonly captions: readonly string[];
}

/** A row or column field of a model pivot. */
interface PivotFormulaField {
  readonly table: string;
  readonly column: string;
}

/** A model pivot that a GETPIVOTDATA call can name. */
export interface PivotFormulaTarget {
  /** The sheet the pivot is on, as formulas name it. */
  readonly sheet: string;
  /** The cells of its output, from its anchor. */
  readonly rows: readonly [first: number, last: number];
  readonly columns: readonly [first: number, last: number];
  readonly values: readonly PivotFormulaValue[];
  readonly fields: readonly PivotFormulaField[];
}

const REFERENCE =
  /^(?:(?:'((?:[^']|'')+)'|([^'!(),"]+))!)?(\$?[A-Za-z]{1,3}\$?\d+)(?::\$?[A-Za-z]{1,3}\$?\d+)?$/u;
const NUMBER = /^-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?$/u;

/** A bracketed model name, with `]` doubled as DAX and MDX spell it. */
function bracket(name: string): string {
  return `[${name.replaceAll("]", "]]")}]`;
}

function quoted(text: string): string {
  return `"${text.replaceAll('"', '""')}"`;
}

/** The text of a string literal argument, or undefined for any other argument. */
function literal_text(argument: string): string | undefined {
  if (argument.length < 2 || !argument.startsWith('"') || !argument.endsWith('"')) return undefined;
  const body = argument.slice(1, -1);
  if (/(?<!")"(?!")/u.test(body.replaceAll('""', ""))) return undefined;
  return body.replaceAll('""', '"');
}

/**
 * The arguments of the call whose `(` is at `open` in `formula`, split at
 * top-level commas, and the index just past its `)`; undefined when the
 * parentheses do not close.
 */
function call_arguments(
  formula: string,
  open: number,
): { arguments: string[]; end: number } | undefined {
  const parts: string[] = [];
  let depth = 0;
  let start = open + 1;
  let quote = false;
  for (let index = open + 1; index < formula.length; index++) {
    const character = formula[index];
    if (character === '"') quote = !quote;
    if (quote) continue;
    if (character === "(" || character === "{") depth += 1;
    else if ((character === ")" || character === "}") && depth > 0) depth -= 1;
    else if (character === "," && depth === 0) {
      parts.push(formula.slice(start, index).trim());
      start = index + 1;
    } else if (character === ")") {
      parts.push(formula.slice(start, index).trim());
      return { arguments: parts, end: index + 1 };
    }
  }
  return undefined;
}

const FUNCTION = "GETPIVOTDATA(";

/** Whether a GETPIVOTDATA call starts at `index`, not inside a longer name. */
function starts_call(formula: string, index: number): boolean {
  return (
    formula.slice(index, index + FUNCTION.length).toUpperCase() === FUNCTION &&
    !/[\p{L}\p{N}_.]/u.test(formula[index - 1] ?? "")
  );
}

/**
 * `formula` with each GETPIVOTDATA call rewritten by `rewrite`, given the
 * call's arguments; a call `rewrite` declines stays as written.
 */
function rewrite_calls(
  formula: string,
  rewrite: (parts: readonly string[]) => readonly string[] | undefined,
): string {
  if (!formula.toUpperCase().includes(FUNCTION)) return formula;
  let result = "";
  let copied = 0;
  let quote = false;
  for (let index = 0; index < formula.length; index++) {
    if (formula[index] === '"') quote = !quote;
    if (quote || !starts_call(formula, index)) continue;
    const open = index + FUNCTION.length - 1;
    const call = call_arguments(formula, open);
    const replaced = call && rewrite(call.arguments);
    if (!call || !replaced) continue;
    result += `${formula.slice(copied, open)}(${replaced.join(",")})`;
    copied = call.end;
    index = call.end - 1;
  }
  return result + formula.slice(copied);
}

/** The model pivot that the reference argument points into, from a formula on `sheet`. */
function target_of(
  reference: string,
  sheet: string,
  targets: readonly PivotFormulaTarget[],
): PivotFormulaTarget | undefined {
  const match = REFERENCE.exec(reference);
  const cell = match && parseCellReference((match[3] ?? "").replaceAll("$", ""));
  if (!match || !cell) return undefined;
  const named = match[1]?.replaceAll("''", "'") ?? match[2] ?? sheet;
  return targets.find(
    (target) =>
      target.sheet.toLowerCase() === named.toLowerCase() &&
      cell.row >= target.rows[0] &&
      cell.row <= target.rows[1] &&
      cell.col >= target.columns[0] &&
      cell.col <= target.columns[1],
  );
}

/** `formula`, on sheet `sheet`, with its GETPIVOTDATA calls over model pivots in Excel's model names. */
export function modelNamesFormula(
  formula: string,
  sheet: string,
  targets: readonly PivotFormulaTarget[],
): string {
  return rewrite_calls(formula, ([data_field = "", reference = "", ...pairs]) => {
    const target = target_of(reference, sheet, targets);
    const caption = literal_text(data_field)?.toLowerCase();
    const value =
      caption === undefined
        ? undefined
        : target?.values.find((entry) =>
            entry.captions.some((name) => name.toLowerCase() === caption),
          );
    if (!target || !value) return undefined;
    const written = [quoted(`[Measures].${bracket(value.measure)}`), reference];
    for (let index = 0; index < pairs.length; index += 2) {
      const name = literal_text(pairs[index] ?? "")?.toLowerCase();
      const field = target.fields.find((entry) => entry.column.toLowerCase() === name);
      const item = pairs[index + 1] ?? "";
      const text = literal_text(item) ?? (NUMBER.test(item) ? item : undefined);
      if (!field || text === undefined) return undefined;
      const unique = `${bracket(field.table)}.${bracket(field.column)}`;
      written.push(quoted(unique), quoted(`${unique}.&${bracket(text)}`));
    }
    return written;
  });
}

const MEASURE_NAME = /^\[Measures\]\.\[((?:[^\]]|\]\])+)\]$/u;
const FIELD_NAME = /^\[(?:[^\]]|\]\])+\]\.\[((?:[^\]]|\]\])+)\]$/u;
const ITEM_NAME = /^\[(?:[^\]]|\]\])+\]\.\[((?:[^\]]|\]\])+)\]\.&\[((?:[^\]]|\]\])*)\]$/u;

/** `formula`, on sheet `sheet`, with its GETPIVOTDATA calls over model pivots in Sheetwrite's names. */
export function captionNamesFormula(
  formula: string,
  sheet: string,
  targets: readonly PivotFormulaTarget[],
): string {
  return rewrite_calls(formula, ([data_field = "", reference = "", ...pairs]) => {
    const target = target_of(reference, sheet, targets);
    const measure = MEASURE_NAME.exec(literal_text(data_field) ?? "")?.[1]?.replaceAll("]]", "]");
    const value = target?.values.find((entry) => entry.measure === measure);
    const caption = value?.captions[0];
    if (!target || caption === undefined) return undefined;
    const written = [quoted(caption), reference];
    for (let index = 0; index < pairs.length; index += 2) {
      const field = FIELD_NAME.exec(literal_text(pairs[index] ?? "") ?? "")?.[1];
      const item = ITEM_NAME.exec(literal_text(pairs[index + 1] ?? "") ?? "")?.[2];
      if (field === undefined || item === undefined) return undefined;
      const text = item.replaceAll("]]", "]");
      // A number item is a number, as a pivot of numbers groups it.
      written.push(
        quoted(field.replaceAll("]]", "]")),
        NUMBER.test(text) && String(Number(text)) === text ? text : quoted(text),
      );
    }
    return written;
  });
}
