// What older versions saved, in today's form: workbooks, recorded edits and edits
// that still wait to be sent. A value without anything old in it is returned as it
// is, and no input is changed.

import { styleEditsOfOld } from "./old-style-edits.js";
import {
  cellStyleOfOld,
  changeOfOldStyle,
  columnStyleOfOld,
  OLD_PLAIN_STYLE,
} from "./old-styles.js";
import { ownValue } from "./plain-data.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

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
  const upgraded_column = without_type(with_one_number_format(column));
  if (!is_fields(upgraded_column)) return upgraded_column;

  const with_style = with_field(upgraded_column, "cellStyle", columnStyleOfOld);
  return with_field(with_style, "headerStyle", changeOfOldStyle);
}

function upgrade_columns(columns: unknown): unknown {
  return upgraded(columns, upgrade_column);
}

function upgrade_rules(rules: unknown): unknown {
  return upgraded(rules, (rule) =>
    is_fields(rule) ? with_field(rule, "style", changeOfOldStyle) : rule,
  );
}

/** A filter or a sort by color holds the format that it looks for, at any depth. */
function upgrade_filter(element: unknown): unknown {
  if (!is_fields(element)) return element;

  const with_style = with_field(element, "differentialStyle", changeOfOldStyle);
  return with_field(with_style, "children", (children) => upgraded(children, upgrade_filter));
}

function upgrade_table(table: unknown): unknown {
  if (!is_fields(table)) return table;
  return with_field(with_field(table, "autoFilter", upgrade_filter), "sortState", upgrade_filter);
}

/** The old ranges of a sheet's links, each a link's only one. */
function link_ranges(links: unknown): Range[] {
  if (!Array.isArray(links)) return [];

  return links.flatMap((link) => {
    const range = is_fields(link) ? (ownValue(link, "range") ?? ownValue(link, "ranges")) : [];
    return (Array.isArray(range) ? range : [range]).filter(
      (entry) => is_fields(entry) && is_fields(entry.start) && is_fields(entry.end),
    ) as Range[];
  });
}

/** The cells of a sheet whose columns and links are still as they were saved. */
function upgrade_cells(blocks: unknown, columns: unknown, links: readonly Range[]): unknown {
  const column_at = (col: number): unknown => (Array.isArray(columns) ? columns[col] : undefined);
  const is_linked = (row: number, col: number): boolean =>
    links.some(
      ({ start, end }) => row >= start.row && row <= end.row && col >= start.col && col <= end.col,
    );

  return upgraded(blocks, (block) => {
    if (!is_fields(block)) return block;

    const first_row = Number(ownValue(block, "startRow"));
    const first_col = Number(ownValue(block, "startCol"));
    return with_field(block, "cells", (cells) =>
      upgraded(cells, (cell) => {
        if (!is_fields(cell)) return cell;

        const row = first_row + Number(ownValue(cell, "rowOffset"));
        const col = first_col + Number(ownValue(cell, "colOffset"));
        return with_field(cell, "style", (style) =>
          cellStyleOfOld(style, column_at(col), is_linked(row, col)),
        );
      }),
    );
  });
}

function upgrade_sheet(sheet: unknown): unknown {
  if (!is_fields(sheet)) return sheet;

  const columns = upgraded(ownValue(sheet, "columns"), (column) =>
    without_type(with_one_number_format(column)),
  );
  const all_with_ranges = (list: unknown) => upgraded(list, with_ranges);
  const with_links = with_field(sheet, "hyperlinks", all_with_ranges);
  const with_protection = with_field(with_links, "protectedRanges", all_with_ranges);
  const links = link_ranges(ownValue(sheet, "hyperlinks"));
  const with_cells = with_field(with_protection, "cells", (cells) =>
    upgrade_cells(cells, columns, links),
  );
  const with_rules = with_field(with_cells, "conditionalFormats", upgrade_rules);
  const with_tables = with_field(with_rules, "tables", (tables) => upgraded(tables, upgrade_table));
  return with_field(with_tables, "columns", upgrade_columns);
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
    case "setSheetMeta":
      return with_field(operation, "patch", (patch) =>
        is_fields(patch) ? with_field(patch, "conditionalFormats", upgrade_rules) : patch,
      );
    case "addTable":
      return with_field(operation, "table", upgrade_table);
    case "updateTable":
      return with_field(operation, "patch", upgrade_table);
    default:
      return operation;
  }
}

/** `column` without a format that sets nothing: today that is a plain one, not none. */
function without_empty_style(column: unknown): unknown {
  if (!is_fields(column)) return column;

  const { cellStyle: style, ...rest } = column;
  return is_fields(style) && Object.keys(style).length === 0 ? rest : column;
}

function upgrade_saved_sheet(sheet: unknown): unknown {
  if (!is_fields(sheet)) return sheet;
  return upgrade_sheet(
    with_field(sheet, "columns", (columns) => upgraded(columns, without_empty_style)),
  );
}

/**
 * A workbook, to be checked like any other afterwards. Since 0.9 every saved workbook says
 * what a plain cell looks like, so one that doesn't is old.
 */
export function upgradeOldSnapshot(snapshot: unknown): unknown {
  if (!is_fields(snapshot)) return snapshot;

  const workbook = ownValue(snapshot, "workbook");
  if (!is_fields(workbook) || Object.hasOwn(workbook, "plainStyle")) return snapshot;

  return {
    ...with_field(snapshot, "sheets", (sheets) => upgraded(sheets, upgrade_saved_sheet)),
    workbook: { ...workbook, plainStyle: OLD_PLAIN_STYLE },
  };
}

/** `operation` with today's formats, or as it is when it isn't valid: its check says why. */
function with_todays_styles(operation: unknown): unknown[] {
  try {
    return styleEditsOfOld(operation as DocumentOp);
  } catch {
    return [operation];
  }
}

/** The operations of a recorded or waiting edit, to be checked like any others afterwards. */
export function upgradeOldOperations(operations: unknown): unknown {
  if (!Array.isArray(operations)) return operations;

  const today = operations.map(upgrade_operation).flatMap(with_todays_styles);
  const is_same =
    today.length === operations.length && today.every((entry, at) => entry === operations[at]);
  return is_same ? operations : today;
}

/** A waiting edit with its operations in today's form. */
export function upgradeOldCommit<T>(commit: T): T {
  if (!is_fields(commit)) return commit;

  return with_field(commit, "operations", upgradeOldOperations) as T;
}
