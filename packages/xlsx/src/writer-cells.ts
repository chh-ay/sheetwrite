import type { CellScalar, SheetSnapshot, SnapshotCell, WorkbookSnapshot } from "@sheetwrite/core";
import { cellA1, colToA1 } from "@sheetwrite/core/codec";
import { formulaCallsExternalData } from "@sheetwrite/core/external-links";

import { DYNAMIC_ARRAY_CELL_METADATA } from "./dynamic-array.js";
import { ERROR_VALUES } from "./external-links.js";
import { formulaSpelling, formulaTable } from "./formula.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import {
  isRichErrorCode,
  RICH_ERROR_CACHED,
  type RichError,
  type RichErrorCode,
  RichErrorValues,
  SPILL_SUB_TYPES,
} from "./rich-errors.js";
import { StylesRegistry } from "./styles.js";
import type { AbsoluteCell } from "./writer.js";
import { encodeXstring, escapeXml } from "./xml.js";

export function quotedSheet(name: string): string {
  return `'${name.replaceAll("'", "''")}'`;
}

function formula_for_reference(snapshot: WorkbookSnapshot, source: SnapshotCell["value"]): string {
  if (source.kind !== "ref") throw new TypeError("Sheetwrite: expected reference cell");
  const target = snapshot.sheets.find((sheet) => sheet.id === source.target.sheet);
  if (!target) return "#REF!";
  return `${quotedSheet(target.name)}!${cellA1(source.target.row, source.target.col)}`;
}

function without_equals(formula: string): string {
  return formula.startsWith("=") ? formula.slice(1) : formula;
}

/** How a formula cell is saved. Only `formula` stays a formula in the file. */
export type SavedFormula =
  | { readonly kind: "formula"; readonly text: string; readonly array: boolean }
  | { readonly kind: "external"; readonly text: string }
  | { readonly kind: "refused"; readonly text: string; readonly reason: string };

export function savedFormula(
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  value: Extract<SnapshotCell["value"], { kind: "formula" | "ref" }>,
  at: Pick<AbsoluteCell, "row" | "col">,
  context: XlsxCodecContext,
): SavedFormula {
  const typed =
    value.kind === "ref" ? formula_for_reference(snapshot, value) : without_equals(value.src);
  if (formulaCallsExternalData(typed)) return { kind: "external", text: typed };
  if (value.kind === "ref") return { kind: "formula", text: typed, array: false };
  const reason = context.refusedFormulas?.get(value.src);
  if (reason !== undefined) return { kind: "refused", text: typed, reason };
  const table = formulaTable(sheet, value.src, at.row, at.col);
  let text = without_equals(formulaSpelling(context.formulas, value.src, table));
  text = context.externalFormula?.(text) ?? text;
  text = context.modelFormula?.(text, sheet.name) ?? text;
  return { kind: "formula", text, array: context.arrayFormulas?.has(value.src) === true };
}

/** One installed spill and the values it shows, as core computes them for an export. */
export interface SpillOutput {
  readonly row: number;
  readonly col: number;
  readonly rows: number;
  readonly cols: number;
  /** Every covered cell's value, row by row: the formula's own value first. */
  readonly values: readonly CellScalar[];
}

/** A formula cell's current value, as core computes it for an export. */
export interface FormulaValue {
  readonly row: number;
  readonly col: number;
  readonly value: CellScalar;
  /** For a formula whose spill something blocks: the rows and columns it would cover. */
  readonly blockedSpill?: { readonly rows: number; readonly cols: number };
  /** For a formula's own `#CALC!`: Excel's sub-type for why. */
  readonly calcSubType?: number;
  /** Whether Excel calculates the formula always: volatile, circular, a blocked spill, or reading one. */
  readonly calculateAlways?: true;
}

/** Columns per row in a `SheetDynamicArrays` key; above any sheet's column count. */
const SPILL_KEY_COLUMNS = 2 ** 24;

/** The key of the cell at `row`, `col` in `SheetDynamicArrays.spills` and `.values`. */
export function spillKey(row: number, col: number): number {
  return row * SPILL_KEY_COLUMNS + col;
}

/** A worksheet's formula results while its cells are written. */
export interface SheetDynamicArrays {
  /** The installed spills, by `spillKey` of their formula cell. */
  readonly spills: ReadonlyMap<number, SpillOutput>;
  /** Each formula cell's current value, by `spillKey`; written as its cached `<v>`. */
  readonly values: ReadonlyMap<number, FormulaValue>;
  /** The `spillKey` of each cell a spill covers with an error. */
  readonly spilledErrors: ReadonlySet<number>;
  /** Set once a cell is written as a dynamic array. */
  written: boolean;
}

/** A value still loading from a datasource page; it has no result to cache yet. */
const LOADING_ERROR = "#GETTING_DATA";
/** The error Excel 365 saves for a typed `#GETTING_DATA`, which a file cannot hold. */
const LOADING_ERROR_SAVED = "#N/A";
/** An async host function that has not returned yet; it has no result to cache yet. */
const BUSY_ERROR = "#BUSY!";

/** The `t` and `vm` attributes and `<v>` element of a cell's value. */
interface CellValueXml {
  readonly type: string;
  readonly metadata: string;
  readonly element: string;
}

const UNCACHED: CellValueXml = { type: "", metadata: "", element: "" };

/** A rich error cell: `#VALUE!` for older readers, and `vm` naming `error`. */
function rich_error_value(context: XlsxCodecContext, error: RichError): CellValueXml {
  const metadata = (context.richErrorValues ??= new RichErrorValues()).valueMetadata(error);
  return { type: ' t="e"', metadata: ` vm="${metadata}"`, element: `<v>${RICH_ERROR_CACHED}</v>` };
}

/**
 * Why a formula shows `#SPILL!` or `#CALC!`, as Excel records it: a blocked
 * spill with its sub-type and size, its own `#CALC!` with its sub-type, or an
 * error that came from another cell.
 */
function formula_error(
  sheet: SheetSnapshot,
  error: RichErrorCode,
  formula: FormulaValue | undefined,
): RichError {
  if (error === "#CALC!" && formula?.calcSubType !== undefined) {
    return { kind: "calc", subType: formula.calcSubType };
  }
  const blocked = error === "#SPILL!" ? formula?.blockedSpill : undefined;
  if (formula === undefined || blocked === undefined) return { kind: "propagated", error };
  const row_end = formula.row + blocked.rows - 1;
  const col_end = formula.col + blocked.cols - 1;
  // Excel writes no size for a spill that runs past the sheet's edge.
  if (row_end >= sheet.rowCount || col_end >= sheet.columns.length) {
    return { kind: "spill", subType: SPILL_SUB_TYPES.pastEdge, rowOffset: 0, colOffset: 0 };
  }
  const meets = (row_start: number, col_start: number, row_last: number, col_last: number) =>
    row_start <= row_end &&
    row_last >= formula.row &&
    col_start <= col_end &&
    col_last >= formula.col;
  const sub_type = sheet.tables?.some(({ range }) =>
    meets(range.start.row, range.start.col, range.end.row, range.end.col),
  )
    ? SPILL_SUB_TYPES.table
    : sheet.merges?.some((merge) => meets(merge.r0, merge.c0, merge.r1, merge.c1))
      ? SPILL_SUB_TYPES.merged
      : SPILL_SUB_TYPES.blocked;
  return {
    kind: "spill",
    subType: sub_type,
    rowOffset: blocked.rows - 1,
    colOffset: blocked.cols - 1,
  };
}

/**
 * A formula's cached value, as Excel writes it: a circular reference shows
 * 0 or its kept value, which is cached as it is; a loading or busy value is left
 * uncached, and Excel calculates it on load. `formula` is the formula's
 * current value from core, which says why it shows `#SPILL!` or `#CALC!`.
 */
function cached_value(
  value: CellScalar | undefined,
  formula: FormulaValue | undefined,
  sheet: SheetSnapshot,
  context: XlsxCodecContext,
): CellValueXml {
  if (value === undefined || value === null || value === LOADING_ERROR || value === BUSY_ERROR) {
    return UNCACHED;
  }
  if (typeof value === "number") return { type: "", metadata: "", element: `<v>${value}</v>` };
  if (typeof value === "boolean") {
    return { type: ' t="b"', metadata: "", element: `<v>${value ? 1 : 0}</v>` };
  }
  if (isRichErrorCode(value)) {
    return rich_error_value(context, formula_error(sheet, value, formula));
  }
  if (Object.hasOwn(ERROR_VALUES, value)) {
    return { type: ' t="e"', metadata: "", element: `<v>${value}</v>` };
  }
  return { type: ' t="str"', metadata: "", element: `<v>${escapeXml(encodeXstring(value))}</v>` };
}

/** Column letters by column index, filled as cells are written. */
const column_letters: string[] = [];

/** `cellA1` with each column's letters computed once. */
function cell_reference(row: number, col: number): string {
  return `${(column_letters[col] ??= colToA1(col))}${row + 1}`;
}

/**
 * A cell, written as Excel stores it. A formula whose result is an array, or
 * that `arrays` lists as an installed spill, is written as a dynamic array:
 * `cm` names the dynamic-array metadata and `<f>` covers the spill. A formula
 * carries its current value as the cached `<v>`, as Excel writes it, so
 * previews and readers that don't calculate show it.
 */
export function cellXml(
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  cell: AbsoluteCell,
  styles: StylesRegistry,
  context: XlsxCodecContext,
  arrays: SheetDynamicArrays,
): string {
  const column = sheet.columns[cell.col];
  if (!column) throw new RangeError(`Sheetwrite: XLSX cell column ${cell.col} is out of range`);
  const style_id = styles.cellStyleId(column, cell.source.style);
  const reference = cell_reference(cell.row, cell.col);
  const style_attribute = style_id ? ` s="${style_id}"` : "";
  const value = cell.source.value;
  if (value.kind === "formula" || value.kind === "ref") {
    const saved = savedFormula(snapshot, sheet, value, cell, context);
    if (saved.kind === "external") {
      emitWarning(context, {
        code: "external-formula",
        message: "External-data formula was neutralized as inert text on export",
        sheet: sheet.name,
        cell: reference,
      });
      return `<c r="${reference}"${style_attribute} t="inlineStr"><is><t xml:space="preserve">${escapeXml(encodeXstring(`=${saved.text}`))}</t></is></c>`;
    }
    if (saved.kind === "refused") {
      // Excel would remove the formula when it opens the file; it keeps the value.
      emitWarning(context, {
        code: "formula-loss",
        message: `Formula ${saved.text} was written as its value because Excel refuses it (${saved.reason})`,
        sheet: sheet.name,
        cell: reference,
      });
      const current = arrays.values.get(spillKey(cell.row, cell.col))?.value ?? null;
      if (typeof current === "string" && isRichErrorCode(current)) {
        const written = rich_error_value(context, { kind: "constant", error: current });
        return `<c r="${reference}"${style_attribute}${written.type}${written.metadata}>${written.element}</c>`;
      }
      if (typeof current === "string" && Object.hasOwn(ERROR_VALUES, current)) {
        return `<c r="${reference}"${style_attribute} t="e"><v>${current}</v></c>`;
      }
      return literal_xml(reference, style_attribute, current, context);
    }
    const text = escapeXml(encodeXstring(saved.text));
    const key = spillKey(cell.row, cell.col);
    const spill = value.kind === "formula" ? arrays.spills.get(key) : undefined;
    const formula_value = arrays.values.get(key);
    const cached = cached_value(
      spill === undefined ? formula_value?.value : spill.values[0],
      spill === undefined ? formula_value : undefined,
      sheet,
      context,
    );
    // Excel stores a formula it calculates always with `ca`, and an array one
    // also with `aca`, in this attribute order.
    const always = formula_value?.calculateAlways === true;
    if (spill === undefined && !saved.array) {
      return `<c r="${reference}"${style_attribute}${cached.type}${cached.metadata}><f${always ? ' ca="1"' : ""}>${text}</f>${cached.element}</c>`;
    }
    arrays.written = true;
    const area =
      spill && (spill.rows > 1 || spill.cols > 1)
        ? `${reference}:${cellA1(spill.row + spill.rows - 1, spill.col + spill.cols - 1)}`
        : reference;
    return `<c r="${reference}"${style_attribute}${cached.type} cm="${DYNAMIC_ARRAY_CELL_METADATA}"${cached.metadata}><f t="array"${always ? ' aca="1"' : ""} ref="${area}"${always ? ' ca="1"' : ""}>${text}</f>${cached.element}</c>`;
  }
  // A typed error constant is an error cell, as Excel writes `#N/A` typed in
  // a cell. Excel saves a typed `#GETTING_DATA` as `#N/A`, and the newer
  // errors as rich values; a spill passes them on from another cell.
  if (value.kind === "error") {
    const error = value.error;
    const written = isRichErrorCode(error)
      ? rich_error_value(context, {
          kind: arrays.spilledErrors.has(spillKey(cell.row, cell.col)) ? "propagated" : "constant",
          error,
        })
      : {
          type: ' t="e"',
          metadata: "",
          element: `<v>${error === LOADING_ERROR ? LOADING_ERROR_SAVED : error}</v>`,
        };
    return `<c r="${reference}"${style_attribute}${written.type}${written.metadata}>${written.element}</c>`;
  }
  return literal_xml(reference, style_attribute, value.value, context);
}

/** A cell holding `value`, as Excel writes a typed value. */
function literal_xml(
  reference: string,
  style_attribute: string,
  value: CellScalar,
  context: XlsxCodecContext,
): string {
  if (value === null) return `<c r="${reference}"${style_attribute}/>`;
  if (typeof value === "string") {
    const index = context.sharedStrings?.index(value);
    if (index !== undefined) {
      return `<c r="${reference}"${style_attribute} t="s"><v>${index}</v></c>`;
    }
    return `<c r="${reference}"${style_attribute} t="inlineStr"><is><t xml:space="preserve">${escapeXml(encodeXstring(value))}</t></is></c>`;
  }
  if (typeof value === "boolean") {
    return `<c r="${reference}"${style_attribute} t="b"><v>${value ? 1 : 0}</v></c>`;
  }
  return `<c r="${reference}"${style_attribute}><v>${value}</v></c>`;
}

function hyperlink_row_styles(
  sheet: SheetSnapshot,
): (row: number, cells: readonly AbsoluteCell[]) => readonly AbsoluteCell[] {
  const pending = (sheet.hyperlinks ?? [])
    .map((hyperlink, index) => ({
      hyperlink,
      index,
      style: hyperlink.style,
    }))
    .sort((left, right) => left.hyperlink.range.start.row - right.hyperlink.range.start.row);
  let next = 0;
  let active: typeof pending = [];
  return (row, cells) => {
    active = active.filter(({ hyperlink }) => hyperlink.range.end.row >= row);
    let added = false;
    while (next < pending.length) {
      const entry = pending[next];
      if (!entry || entry.hyperlink.range.start.row > row) break;
      next += 1;
      if (entry.hyperlink.range.end.row < row) continue;
      active.push(entry);
      added = true;
    }
    // Preserve the same last-link-wins overlay order as the workbook renderer.
    if (added) active.sort((left, right) => left.index - right.index);
    if (active.length === 0 || cells.length === 0) return cells;
    const overlays = new Map<number, AbsoluteCell>();
    for (const { hyperlink, style } of active) {
      let low = 0;
      let high = cells.length;
      while (low < high) {
        const middle = Math.floor((low + high) / 2);
        const cell = cells[middle];
        if (cell && cell.col < hyperlink.range.start.col) low = middle + 1;
        else high = middle;
      }
      for (let index = low; index < cells.length; index++) {
        const cell = overlays.get(index) ?? cells[index];
        if (!cell || cell.col > hyperlink.range.end.col) break;
        overlays.set(index, {
          ...cell,
          source: {
            ...cell.source,
            style: {
              color: "#0563C1",
              underline: true,
              ...sheet.columns[cell.col]?.cellStyle,
              ...cell.source.style,
              ...style,
            },
          },
        });
      }
    }
    return overlays.size === 0 ? cells : cells.map((cell, index) => overlays.get(index) ?? cell);
  };
}

export function* hyperlinkStyledRows(
  sheet: SheetSnapshot,
  rows: Iterable<{ row: number; cells: readonly AbsoluteCell[] }>,
): Generator<{ row: number; cells: readonly AbsoluteCell[] }> {
  const apply_styles = hyperlink_row_styles(sheet);
  for (const { row, cells } of rows) yield { row, cells: apply_styles(row, cells) };
}
