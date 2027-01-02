// The worksheet `<autoFilter>` Excel reads: the range and each filtered
// column's condition (ECMA-376 Part 1, 18.3.2).

import type {
  AutoFilter,
  CellScalar,
  Column,
  ColumnFilter,
  FilterCondition,
  SheetSnapshot,
} from "@sheetwrite/core";
import { cellA1, formatNumber, shownNumberFormat } from "@sheetwrite/core/codec";

import { encodeXstring, escapeXml } from "./xml.js";

const OPERATORS: Readonly<Record<"eq" | "neq" | "gt" | "gte" | "lt" | "lte", string>> = {
  eq: "equal",
  neq: "notEqual",
  gt: "greaterThan",
  gte: "greaterThanOrEqual",
  lt: "lessThan",
  lte: "lessThanOrEqual",
};

const attribute = (value: string): string => escapeXml(encodeXstring(value));

function custom_filter(op: keyof typeof OPERATORS, val: string): string {
  const operator = op === "eq" ? "" : ` operator="${OPERATORS[op]}"`;
  return `<customFilter${operator} val="${attribute(val)}"/>`;
}

/** A condition as Excel's dialog writes it: "begins with ab" is `equal ab*`. */
function condition_xml(condition: FilterCondition): string {
  const value = String(condition.value);
  switch (condition.op) {
    case "beginsWith":
      return custom_filter("eq", `${value}*`);
    case "endsWith":
      return custom_filter("eq", `*${value}`);
    case "contains":
      return custom_filter("eq", `*${value}*`);
    case "notContains":
      return custom_filter("neq", `*${value}*`);
    default:
      return custom_filter(condition.op, value);
  }
}

/**
 * The text a value shows in its cells, which Excel's value lists name it by:
 * a number in the format of its first cell in the list, else the column's.
 */
function value_text(
  value: Exclude<CellScalar, null>,
  formats: ReadonlyMap<number, string | undefined>,
  column: Column | undefined,
): string {
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  if (typeof value === "string") return value;

  const format = formats.has(value) ? formats.get(value) : shownNumberFormat(null, column);
  return formatNumber(value, format, column?.numberLocale);
}

/** The number format that the first body cell in `col` with each number shows it in. */
function cell_formats(
  sheet: SheetSnapshot,
  col: number,
  body: { readonly start: number; readonly end: number },
): Map<number, string | undefined> {
  const formats = new Map<number, string | undefined>();
  for (const block of sheet.cells) {
    if (col < block.startCol || col >= block.startCol + block.colCount) continue;
    for (const cell of block.cells) {
      const row = block.startRow + cell.rowOffset;
      if (block.startCol + cell.colOffset !== col || row < body.start || row > body.end) continue;
      const { value } = cell;
      if (value.kind !== "literal" || typeof value.value !== "number") continue;
      if (formats.has(value.value)) continue;
      formats.set(value.value, shownNumberFormat(cell.style ?? null, sheet.columns[col]));
    }
  }
  return formats;
}

function filter_xml(
  filter: ColumnFilter,
  formats: ReadonlyMap<number, string | undefined>,
  column: Column | undefined,
): string {
  switch (filter.kind) {
    case "values": {
      const blank = filter.values.includes(null) ? ' blank="1"' : "";
      const values = filter.values
        .filter((value): value is Exclude<CellScalar, null> => value !== null)
        .map((value) => `<filter val="${attribute(value_text(value, formats, column))}"/>`);
      return `<filters${blank}>${values.join("")}</filters>`;
    }
    case "contains":
      return `<customFilters>${custom_filter("eq", `*${filter.text}*`)}</customFilters>`;
    case "compare":
      return `<customFilters>${custom_filter(filter.op, String(filter.value))}</customFilters>`;
    case "empty":
      return '<filters blank="1"/>';
    case "nonEmpty":
      // Excel writes "non blanks" this way.
      return `<customFilters>${custom_filter("neq", " ")}</customFilters>`;
    case "custom": {
      const and = filter.join === "and" && filter.conditions.length > 1 ? ' and="1"' : "";
      return `<customFilters${and}>${filter.conditions.map(condition_xml).join("")}</customFilters>`;
    }
    case "dynamic":
      return `<dynamicFilter type="${filter.type}"/>`;
  }
}

/**
 * The `filterColumn` of `filter` on sheet column `col` of an AutoFilter whose
 * header row and first column are `area.start` and last row `area.end.row`.
 * `attributes` are further attributes of the element, already escaped.
 */
export function filterColumnXml(
  sheet: SheetSnapshot,
  col: number,
  filter: ColumnFilter,
  area: {
    readonly start: { readonly row: number; readonly col: number };
    readonly end: { readonly row: number };
  },
  attributes = "",
): string {
  // Only a value list names numbers by their text, so only it reads cells.
  const formats =
    filter.kind === "values"
      ? cell_formats(sheet, col, { start: area.start.row + 1, end: area.end.row })
      : new Map<number, string | undefined>();
  const xml = filter_xml(filter, formats, sheet.columns[col]);
  return `<filterColumn colId="${col - area.start.col}"${attributes}>${xml}</filterColumn>`;
}

/**
 * The sheet's `<autoFilter>`, with a `filterColumn` for each filter inside its
 * range, and then `sort`, the XML of its `sortState`.
 */
export function autoFilterXml(sheet: SheetSnapshot, autoFilter: AutoFilter, sort: string): string {
  const { start, end } = autoFilter.range;
  const columns = (sheet.filters ?? [])
    .filter(([col]) => col >= start.col && col <= end.col)
    .sort(([left], [right]) => left - right)
    .map(([col, filter]) => filterColumnXml(sheet, col, filter, autoFilter.range));
  const ref = `${cellA1(start.row, start.col)}:${cellA1(end.row, end.col)}`;
  const content = columns.join("") + sort;
  return content
    ? `<autoFilter ref="${ref}">${content}</autoFilter>`
    : `<autoFilter ref="${ref}"/>`;
}
