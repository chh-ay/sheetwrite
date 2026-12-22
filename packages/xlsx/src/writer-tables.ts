import type {
  ColumnFilter,
  SheetSnapshot,
  WorkbookSnapshot,
  WorkbookTableTotalsFunction,
  WorkbookTableXmlElement,
} from "@sheetwrite/core";
import { cellA1, labelToCol } from "@sheetwrite/core/codec";
import { formulaContainsExternalReference } from "@sheetwrite/core/external-links";

import { areaA1 } from "./cell-reference.js";
import { MAIN_NS } from "./format.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import { StylesRegistry } from "./styles.js";
import { filterColumnXml } from "./writer-autofilter.js";
import { savedFormula } from "./writer-cells.js";
import type { AbsoluteCell } from "./writer.js";
import { encodeXstring, escapeXml, XmlBuffer, xstringAttribute } from "./xml.js";

/** A rule's start tag and text, before its children. */
function append_rule_start(
  xml: XmlBuffer,
  rule: WorkbookTableXmlElement,
  styles: StylesRegistry,
): void {
  xml.append(`<${rule.name}`);
  for (const [name, value] of Object.entries(rule.attributes)) {
    xml.append(` ${name}="${escapeXml(value)}"`);
  }
  if (rule.differentialStyle) {
    xml.append(` dxfId="${styles.registerDifferential(rule.differentialStyle)}"`);
  }
  xml.append(">");
  xml.append(escapeXml(rule.text));
}

export function appendTableRule(
  xml: XmlBuffer,
  rule: WorkbookTableXmlElement,
  styles: StylesRegistry,
): void {
  append_rule_start(xml, rule, styles);
  for (const child of rule.children) appendTableRule(xml, child, styles);
  xml.append(`</${rule.name}>`);
}

type WrittenTable = NonNullable<SheetSnapshot["tables"]>[number];

/** A1 references such as `A2:C9` or `B2`; `$` markers are accepted. */
const A1_REFERENCE = /^\$?([A-Za-z]{1,3})\$?(\d+)(?::\$?([A-Za-z]{1,3})\$?(\d+))?$/u;

/** Whether every `ref` in a kept worksheet `sortState` lies inside the sheet. */
export function sortStateFits(rule: WorkbookTableXmlElement, rows: number, cols: number): boolean {
  const reference = rule.attributes.ref;
  if (reference !== undefined) {
    const match = A1_REFERENCE.exec(reference);
    if (!match) return false;

    const [, start_col = "", start_row, end_col = start_col, end_row = start_row] = match;
    const last_col = Math.max(
      labelToCol(start_col.toUpperCase()),
      labelToCol(end_col.toUpperCase()),
    );
    const last_row = Math.max(Number(start_row), Number(end_row));
    if (last_col >= cols || last_row > rows) return false;
  }
  return rule.children.every((child) => sortStateFits(child, rows, cols));
}

/**
 * Re-anchor stored autofilter and sort references to the table's current
 * rectangle. Row and column edits move `table.range` but not these strings,
 * and Excel repairs a table whose filter or sort ref disagrees with its own.
 * Returns null when a column rule no longer falls inside the table.
 */
function anchored_table_rule(
  rule: WorkbookTableXmlElement,
  table: WrittenTable,
): WorkbookTableXmlElement | null {
  const c0 = table.range.start.col;
  const c1 = table.range.end.col;
  const first_data = table.range.start.row + (table.headerRow ? 1 : 0);
  const last_data = table.range.end.row - (table.totalsRow ? 1 : 0);
  const span = (left: number, right: number, top: number): string =>
    `${cellA1(top, left)}:${cellA1(last_data, right)}`;
  if (rule.name === "autoFilter") {
    const children: WorkbookTableXmlElement[] = [];
    for (const child of rule.children) {
      if (child.name === "filterColumn") {
        const col_id = Number(child.attributes.colId);
        if (!Number.isSafeInteger(col_id) || col_id < 0 || col_id > c1 - c0) return null;
        children.push(child);
        continue;
      }
      const anchored = anchored_table_rule(child, table);
      if (!anchored) return null;
      children.push(anchored);
    }
    return {
      ...rule,
      attributes: { ...rule.attributes, ref: span(c0, c1, table.range.start.row) },
      children,
    };
  }
  if (rule.name !== "sortState") return rule;
  if (last_data < first_data) return null;
  const children: WorkbookTableXmlElement[] = [];
  for (const condition of rule.children) {
    const match = /^\$?([A-Za-z]{1,3})\$?\d*(?::\$?([A-Za-z]{1,3})\$?\d*)?$/u.exec(
      condition.attributes.ref ?? "",
    );
    const left = match?.[1];
    if (!left) return null;
    const start = labelToCol(left.toUpperCase());
    const end = labelToCol((match[2] ?? left).toUpperCase());
    if (start < c0 || end > c1 || end < start) return null;
    children.push({
      ...condition,
      attributes: { ...condition.attributes, ref: span(start, end, first_data) },
    });
  }
  return { ...rule, attributes: { ...rule.attributes, ref: span(c0, c1, first_data) }, children };
}

/**
 * The table's re-anchored `autoFilter`: a `filterColumn` for each column
 * filter, merged in colId order with the kept Excel ones. A column filter
 * wins over a kept `filterColumn` of its column, which lends it only its
 * button flags. The kept rules that are not columns, such as a sortState,
 * come after them.
 */
function append_table_auto_filter(
  xml: XmlBuffer,
  auto_filter: WorkbookTableXmlElement,
  table: WrittenTable,
  sheet: SheetSnapshot,
  styles: StylesRegistry,
): void {
  const filters = new Map<number, ColumnFilter>();
  if (table.headerRow) {
    for (const [index, column] of table.columns.entries()) {
      if (column.filter) filters.set(index, column.filter);
    }
  }
  const kept_columns = auto_filter.children.filter((child) => child.name === "filterColumn");
  const col_ids = [
    ...new Set([...filters.keys(), ...kept_columns.map((child) => Number(child.attributes.colId))]),
  ].sort((left, right) => left - right);
  const area = {
    start: table.range.start,
    end: { row: table.range.end.row - (table.totalsRow ? 1 : 0) },
  };

  append_rule_start(xml, auto_filter, styles);
  for (const col_id of col_ids) {
    const kept = kept_columns.filter((child) => Number(child.attributes.colId) === col_id);
    const filter = filters.get(col_id);
    if (!filter) {
      for (const child of kept) appendTableRule(xml, child, styles);
      continue;
    }
    const buttons = Object.entries(kept[0]?.attributes ?? {})
      .filter(([name]) => name !== "colId")
      .map(([name, value]) => ` ${name}="${escapeXml(value)}"`)
      .join("");
    xml.append(filterColumnXml(sheet, table.range.start.col + col_id, filter, area, buttons));
  }
  for (const child of auto_filter.children) {
    if (child.name !== "filterColumn") appendTableRule(xml, child, styles);
  }
  xml.append(`</${auto_filter.name}>`);
}

/** The `SUBTOTAL` function numbers that Excel's totals-row list writes. */
const TOTALS_SUBTOTALS: ReadonlyMap<string, WorkbookTableTotalsFunction> = new Map([
  ["101", "average"],
  ["102", "countNums"],
  ["103", "count"],
  ["104", "max"],
  ["105", "min"],
  ["107", "stdDev"],
  ["109", "sum"],
  ["110", "var"],
]);

/** What a `<tableColumn>` says about its totals-row cell. */
interface ColumnTotals {
  readonly label?: string | undefined;
  readonly function?: WorkbookTableTotalsFunction | undefined;
  readonly formula?: WorkbookTableXmlElement | undefined;
}

/**
 * Excel keeps any value under a listed function, and closes by itself when it
 * saves one under `custom`.
 */
const VALUE_TOTALS: ColumnTotals = { function: "sum" };

/**
 * What the table part has to say about a totals-row cell for Excel to open the
 * file: it refuses a formula, number, boolean or error value that no function
 * is declared for, and a label other than the cell's text.
 */
function totals_of_cell(
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  table: WrittenTable,
  column: WrittenTable["columns"][number],
  cell: AbsoluteCell | undefined,
  context: XlsxCodecContext,
): ColumnTotals {
  if (cell === undefined) return {};
  const { value } = cell.source;
  if (value.kind === "literal") {
    if (value.value === null) return {};
    if (typeof value.value === "string") return { label: value.value };
    return VALUE_TOTALS;
  }
  if (value.kind === "error") return VALUE_TOTALS;
  const saved = savedFormula(snapshot, sheet, value, cell, context);
  if (saved.kind !== "formula") return VALUE_TOTALS;
  const call = /^SUBTOTAL\((\d+),(.*)\)$/su.exec(saved.text);

  // A file puts `'` before these characters of a column name in a reference,
  // and brackets of its own around a name with a space at either end.
  const escaped = column.name.replace(/[[\]#']/gu, "'$&");
  const reference = /^ | $/u.test(escaped) ? `[${escaped}]` : escaped;
  const own_column = `${table.name}[${reference}]`;
  const listed = call?.[2] === own_column ? TOTALS_SUBTOTALS.get(call[1] ?? "") : undefined;
  if (listed !== undefined) return { function: listed };

  return {
    function: "custom",
    formula: {
      name: "totalsRowFormula",
      attributes: saved.array ? { array: "1" } : {},
      text: saved.text,
      children: [],
    },
  };
}

/** The declaration a table keeps for when its totals row is shown again. */
function stored_totals(column: WrittenTable["columns"][number]): ColumnTotals {
  const { totalsRowFormula: formula } = column;
  const external = formula !== undefined && formulaContainsExternalReference(formula.text);
  return {
    label: column.totalsRowLabel,
    function: external ? undefined : column.totalsRowFunction,
  };
}

export function tableXml(
  snapshot: WorkbookSnapshot,
  table: WrittenTable,
  nativeId: number,
  sheet: SheetSnapshot,
  context: XlsxCodecContext,
  styles: StylesRegistry,
  /** The `queryTableFieldId` of each column when a query fills the table. */
  queryTableFieldIds: readonly number[] | undefined,
  /** The written cells of the table's last row. */
  lastRow: readonly AbsoluteCell[],
): Uint8Array {
  const ref = areaA1(table.range);
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  // A query table is written as Excel writes one: its row counts only where they differ from the
  // defaults, `totalsRowShown="0"`, an AutoFilter over its header and data, and a `uniqueName`
  // for each column.
  const counts = queryTableFieldIds
    ? ` tableType="queryTable"${table.headerRow ? "" : ' headerRowCount="0"'}${table.totalsRow ? ' totalsRowCount="1"' : ' totalsRowShown="0"'}`
    : ` headerRowCount="${table.headerRow ? 1 : 0}" totalsRowCount="${table.totalsRow ? 1 : 0}"`;
  xml.append(
    `<table xmlns="${MAIN_NS}" id="${nativeId}" name="${escapeXml(encodeXstring(table.name))}" displayName="${escapeXml(encodeXstring(table.name))}" ref="${ref}"${counts}>`,
  );
  if (queryTableFieldIds && !table.autoFilter && table.headerRow) {
    const filtered = {
      start: table.range.start,
      end: { ...table.range.end, row: table.range.end.row - (table.totalsRow ? 1 : 0) },
    };
    xml.append(`<autoFilter ref="${areaA1(filtered)}"/>`);
  }
  for (const rule of [table.autoFilter, table.sortState]) {
    if (!rule) continue;
    const anchored = anchored_table_rule(rule, table);
    if (!anchored) {
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Workbook table ${table.name} ${rule.name} no longer matches the table columns and was not emitted`,
        sheet: sheet.name,
      });
    } else if (rule === table.autoFilter) {
      append_table_auto_filter(xml, anchored, table, sheet, styles);
    } else {
      appendTableRule(xml, anchored, styles);
    }
  }
  xml.append(`<tableColumns count="${table.columns.length}">`);
  const append_stored_formula = (formula: WorkbookTableXmlElement | undefined): void => {
    if (!formula) return;
    if (formulaContainsExternalReference(formula.text)) {
      emitWarning(context, {
        code: "external-formula",
        message: `External-data ${formula.name} on table ${table.name} was not emitted`,
        sheet: sheet.name,
      });
    } else {
      appendTableRule(xml, formula, styles);
    }
  };
  const cells = new Map(lastRow.map((cell) => [cell.col, cell]));
  for (const [index, column] of table.columns.entries()) {
    const totals = table.totalsRow
      ? totals_of_cell(
          snapshot,
          sheet,
          table,
          column,
          cells.get(table.range.start.col + index),
          context,
        )
      : stored_totals(column);
    const name = ` name="${xstringAttribute(column.name)}"`;
    const query_field = queryTableFieldIds
      ? ` uniqueName="${index + 1}"${name} queryTableFieldId="${queryTableFieldIds[index] ?? index + 1}"`
      : name;
    const label =
      totals.label === undefined ? "" : ` totalsRowLabel="${xstringAttribute(totals.label)}"`;
    const totals_function =
      totals.function === undefined ? "" : ` totalsRowFunction="${totals.function}"`;
    xml.append(`<tableColumn id="${index + 1}"${query_field}${label}${totals_function}>`);
    append_stored_formula(column.calculatedColumnFormula);
    if (!table.totalsRow) append_stored_formula(column.totalsRowFormula);
    else if (totals.formula) appendTableRule(xml, totals.formula, styles);
    xml.append("</tableColumn>");
  }
  xml.append("</tableColumns>");
  if (table.style?.name) {
    xml.append(
      `<tableStyleInfo name="${escapeXml(encodeXstring(table.style.name))}" showFirstColumn="${table.style.showFirstColumn ? 1 : 0}" showLastColumn="${table.style.showLastColumn ? 1 : 0}" showRowStripes="${table.style.showRowStripes ? 1 : 0}" showColumnStripes="${table.style.showColumnStripes ? 1 : 0}"/>`,
    );
  } else if (table.style) {
    emitWarning(context, {
      code: "format-loss",
      message: `Workbook table ${table.name} style flags require a named Excel table style and remain only in Sheetwrite metadata`,
      sheet: sheet.name,
    });
  }
  for (const feature of table.unsupportedFeatures ?? []) {
    emitWarning(context, {
      code: "unsupported-feature",
      message: `Workbook table ${table.name} declares unsupported feature ${feature}; it remains in Sheetwrite metadata and was not emitted`,
      sheet: sheet.name,
    });
  }
  xml.append("</table>");
  return xml.finish();
}
