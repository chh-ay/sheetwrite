// What older versions saved, in today's form: workbooks, recorded edits and edits
// that still wait to be sent. A value without anything old in it is returned as it
// is, and no input is changed.

import { ownValue } from "./plain-data.js";

type Fields = Record<string, unknown>;

function is_fields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** `list` with each entry changed by `upgrade`; the same list when none changes. */
function upgraded(list: unknown, upgrade: (entry: unknown) => unknown): unknown {
  if (!Array.isArray(list)) return list;

  const entries = list.map(upgrade);
  return entries.some((entry, index) => entry !== list[index]) ? entries : list;
}

/** `value` with the field changed by `upgrade`; the same object when it doesn't change. */
function with_field(value: Fields, field: string, upgrade: (saved: unknown) => unknown): Fields {
  const saved = ownValue(value, field);
  const today = upgrade(saved);

  return today === saved ? value : { ...value, [field]: today };
}

/** Up to 0.8 a link and a protected range had one `range`, and a link its own `style`. */
function with_ranges(entry: unknown): unknown {
  if (!is_fields(entry) || Object.hasOwn(entry, "ranges")) return entry;

  const range = ownValue(entry, "range");
  if (range === undefined) return entry;

  const { range: _range, style: _style, ...kept } = entry;
  return { ...kept, ranges: [range] };
}

/** The number formats that make typing and dates work as in 0.8's column types. */
const FORMAT_OF_TYPE: ReadonlyMap<unknown, string> = new Map([
  ["text", "@"],
  ["date", "m/d/yyyy"],
]);

/** Up to 0.8 a column had a `type`, which decided when it had no number format. */
function without_type(column: unknown): unknown {
  if (!is_fields(column) || !Object.hasOwn(column, "type")) return column;

  const { type, ...kept } = column;
  const format = FORMAT_OF_TYPE.get(type);
  return format === undefined || ownValue(kept, "numberFormat") !== undefined
    ? kept
    : { ...kept, numberFormat: format };
}

/** Up to 0.8 `cellStyle` could hold a number format too, which won over the column's own. */
function with_one_number_format(column: unknown): unknown {
  if (!is_fields(column)) return column;

  const cell_style = ownValue(column, "cellStyle");
  if (!is_fields(cell_style) || !Object.hasOwn(cell_style, "numberFormat")) return column;

  const { numberFormat: number_format, ...style } = cell_style;
  return {
    ...column,
    cellStyle: style,
    ...(number_format === undefined ? {} : { numberFormat: number_format }),
  };
}

function upgrade_column(column: unknown): unknown {
  return without_type(with_one_number_format(column));
}

function upgrade_columns(columns: unknown): unknown {
  return upgraded(columns, upgrade_column);
}

function upgrade_sheet(sheet: unknown): unknown {
  if (!is_fields(sheet)) return sheet;

  const all_with_ranges = (list: unknown) => upgraded(list, with_ranges);
  const with_links = with_field(sheet, "hyperlinks", all_with_ranges);
  const with_protection = with_field(with_links, "protectedRanges", all_with_ranges);
  return with_field(with_protection, "columns", upgrade_columns);
}

function upgrade_operation(operation: unknown): unknown {
  if (!is_fields(operation)) return operation;

  switch (ownValue(operation, "op")) {
    case "setHyperlink":
      return with_field(operation, "hyperlink", with_ranges);
    case "setProtectedRange":
      return with_field(operation, "protectedRange", with_ranges);
    case "addSheet":
      return with_field(operation, "sheet", upgrade_sheet);
    case "addColumns":
      return with_field(operation, "columns", upgrade_columns);
    case "setColumn":
      return with_field(operation, "patch", upgrade_column);
    default:
      return operation;
  }
}

/** A workbook, to be checked like any other afterwards. */
export function upgradeOldSnapshot(snapshot: unknown): unknown {
  if (!is_fields(snapshot)) return snapshot;

  return with_field(snapshot, "sheets", (sheets) => upgraded(sheets, upgrade_sheet));
}

/** The operations of a recorded or waiting edit, to be checked like any others afterwards. */
export function upgradeOldOperations(operations: unknown): unknown {
  return upgraded(operations, upgrade_operation);
}

/** A waiting edit with its operations in today's form. */
export function upgradeOldCommit<T>(commit: T): T {
  if (!is_fields(commit)) return commit;

  return with_field(commit, "operations", upgradeOldOperations) as T;
}
