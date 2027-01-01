import { colToA1, labelToCol } from "./a1.js";
import { isStyle } from "./cell-style-validation.js";
import { formulaNameKey } from "./name-key.js";
import { rangeInSheet, rangesIntersect } from "./store/ranges.js";
import type { Sheet } from "./types/document.js";
import type { WorkbookTable, WorkbookTableXmlElement } from "./types/table.js";

/** Excel's default style for a new table. */
export const DEFAULT_TABLE_STYLE = "TableStyleMedium2";

/** Excel's built-in table style families and their style counts, as its gallery shows them. */
export const TABLE_STYLE_FAMILIES = [
  ["Light", 21],
  ["Medium", 28],
  ["Dark", 11],
] as const;

/** For a table, a column, a column's ID and a style. The engine refuses longer ones, too. */
export const MAX_TABLE_NAME_LENGTH = 255;

/** Size limits for workbook tables. */
export const DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS = Object.freeze({
  /** The largest number of tables in one workbook. */
  maxTables: 1_024,
  /** The largest number of columns in one table. */
  maxColumnsPerTable: 16_384,
  /** The longest table or column name, in UTF-16 code units. */
  maxNameLength: MAX_TABLE_NAME_LENGTH,
});

/** As many characters as one cell holds in Excel. */
export const MAX_TOTALS_LABEL_LENGTH = 32_767;

/** Stable reason code returned when a workbook table name is rejected. */
export type WorkbookTableNameIssueCode =
  | "empty"
  | "too-long"
  | "invalid-characters"
  | "cell-reference"
  | "duplicate";

/** Result of validating and NFC-normalizing a workbook table name. */
export type WorkbookTableNameValidationResult =
  | { ok: true; name: string }
  | { ok: false; code: WorkbookTableNameIssueCode };

const TABLE_NAME = /^[\p{L}_\\][\p{L}\p{N}_.\\]*$/u;
const A1_REFERENCE = /^[A-Za-z]{1,3}[1-9][0-9]*$/;
const R1C1_REFERENCE = /^R[1-9][0-9]*C[1-9][0-9]*$/i;

/**
 * Locale-independent key used for table and table-column collision checks.
 *
 * @param name - A table or column name.
 * @returns The name in NFC form and upper case, so names that differ only in case match.
 */
export function workbookTableNameKey(name: string): string {
  return formulaNameKey(name);
}

/**
 * Validate and NFC-normalize an ECMA-compatible structured-reference name.
 *
 * @param input - The name to check, such as `Sales_2024`.
 * @param existingNames - Names already in use; a match, ignoring case, gives `duplicate`.
 * @param maxLength - The longest allowed name, in UTF-16 code units; defaults to 255.
 */
export function validateWorkbookTableName(
  input: string,
  existingNames: readonly string[] = [],
  maxLength: number = DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS.maxNameLength,
): WorkbookTableNameValidationResult {
  const name = input.normalize("NFC");
  if (name.length === 0) return { ok: false, code: "empty" };
  if (name.length > maxLength) return { ok: false, code: "too-long" };
  if (!TABLE_NAME.test(name)) return { ok: false, code: "invalid-characters" };
  if (A1_REFERENCE.test(name) || R1C1_REFERENCE.test(name)) {
    return { ok: false, code: "cell-reference" };
  }
  const key = workbookTableNameKey(name);
  if (existingNames.some((candidate) => workbookTableNameKey(candidate) === key)) {
    return { ok: false, code: "duplicate" };
  }
  return { ok: true, name };
}

const TABLE_RULE_MAX_DEPTH = 8;
const TABLE_RULE_MAX_NODES = 16_384;
const TABLE_RULE_MAX_TEXT = 1_048_576;
const TABLE_RULE_FIELDS = new Set(["name", "attributes", "text", "children", "differentialStyle"]);
const XML_TAB = 0x09;
const XML_LINE_FEED = 0x0a;
const XML_CARRIAGE_RETURN = 0x0d;
const XML_FIRST_PRINTABLE = 0x20;
const XML_NONCHARACTER_FFFE = 0xfffe;
const XML_NONCHARACTER_FFFF = 0xffff;

/** XML 1.0 forbids these code units; a char-code scan avoids a control-character regex. */
function has_invalid_xml_character(text: string): boolean {
  for (let index = 0; index < text.length; index++) {
    const code = text.charCodeAt(index);
    if (
      (code < XML_FIRST_PRINTABLE &&
        code !== XML_TAB &&
        code !== XML_LINE_FEED &&
        code !== XML_CARRIAGE_RETURN) ||
      code === XML_NONCHARACTER_FFFE ||
      code === XML_NONCHARACTER_FFFF
    ) {
      return true;
    }
  }
  return false;
}
const TABLE_RULE_CHILDREN: Readonly<Record<string, readonly string[]>> = {
  autoFilter: ["filterColumn", "sortState"],
  filterColumn: ["filters", "customFilters", "top10", "dynamicFilter", "colorFilter", "iconFilter"],
  filters: ["filter", "dateGroupItem"],
  customFilters: ["customFilter"],
  sortState: ["sortCondition"],
  filter: [],
  dateGroupItem: [],
  customFilter: [],
  top10: [],
  dynamicFilter: [],
  colorFilter: [],
  iconFilter: [],
  sortCondition: [],
  calculatedColumnFormula: [],
  totalsRowFormula: [],
};
const TABLE_RULE_ATTRIBUTES: Readonly<Record<string, readonly string[]>> = {
  autoFilter: ["ref"],
  filterColumn: ["colId", "hiddenButton", "showButton"],
  filters: ["blank", "calendarType"],
  filter: ["val"],
  dateGroupItem: ["year", "month", "day", "hour", "minute", "second", "dateTimeGrouping"],
  customFilters: ["and"],
  customFilter: ["operator", "val"],
  top10: ["top", "percent", "val", "filterVal"],
  dynamicFilter: ["type", "val", "maxVal", "valIso", "maxValIso"],
  colorFilter: ["cellColor"],
  iconFilter: ["iconSet", "iconId"],
  sortState: ["ref", "columnSort", "caseSensitive", "sortMethod"],
  sortCondition: ["ref", "descending", "sortBy", "iconSet", "iconId", "customList"],
  calculatedColumnFormula: ["array"],
  totalsRowFormula: ["array"],
};

/**
 * Validate inert table-rule trees before they enter snapshots or XML output.
 * A whitelist prevents this persistence seam from becoming arbitrary markup.
 *
 * @param value - The rule tree to check, from outside your code.
 * @param expectedName - The element name the root must have, such as `autoFilter`.
 * @param budget - Node and text counters shared across several calls; omit for one tree.
 * @returns `true` when the tree is within the allowed elements, depth and size.
 */
export function validWorkbookTableXmlElement(
  value: unknown,
  expectedName: string,
  budget = { nodes: 0, characters: 0 },
): boolean {
  const visit = (candidate: unknown, allowed: readonly string[], depth: number): boolean => {
    if (depth > TABLE_RULE_MAX_DEPTH || ++budget.nodes > TABLE_RULE_MAX_NODES) return false;
    if (!candidate || typeof candidate !== "object" || Array.isArray(candidate)) return false;
    const element = candidate as Record<string, unknown>;
    if (Object.keys(element).some((key) => !TABLE_RULE_FIELDS.has(key))) return false;
    if (typeof element.name !== "string" || !allowed.includes(element.name)) return false;
    const attributes = element.attributes;
    if (!attributes || typeof attributes !== "object" || Array.isArray(attributes)) return false;
    const allowed_attributes = TABLE_RULE_ATTRIBUTES[element.name];
    const allowed_children = TABLE_RULE_CHILDREN[element.name];
    if (!allowed_attributes || !allowed_children) return false;
    if (typeof element.text !== "string" || !Array.isArray(element.children)) return false;
    if (has_invalid_xml_character(element.text)) return false;
    if (element.differentialStyle !== undefined) {
      if (
        (element.name !== "colorFilter" && element.name !== "sortCondition") ||
        !isStyle(element.differentialStyle)
      )
        return false;
    }

    if (element.name === "colorFilter" && element.differentialStyle === undefined) return false;
    if (element.name === "sortCondition") {
      const sort_by = (attributes as Record<string, unknown>).sortBy;
      if (
        (sort_by === "cellColor" || sort_by === "fontColor") &&
        element.differentialStyle === undefined
      )
        return false;
    }

    budget.characters += element.text.length;
    for (const [name, attribute] of Object.entries(attributes)) {
      if (
        !allowed_attributes.includes(name) ||
        typeof attribute !== "string" ||
        has_invalid_xml_character(attribute)
      )
        return false;
      budget.characters += name.length + attribute.length;
    }

    if (budget.characters > TABLE_RULE_MAX_TEXT) return false;
    for (const child of element.children) {
      if (!visit(child, allowed_children, depth + 1)) return false;
    }

    return true;
  };

  return visit(value, [expectedName], 0);
}

const COLUMN_SPAN_REF = /^\$?([A-Za-z]{1,3})(\$?\d*)(?::\$?([A-Za-z]{1,3})(\$?\d*))?$/u;

/**
 * Move one stored A1 span through a column remap, keeping its row parts.
 * Returns null when the span is unreadable or either edge column was deleted.
 */
function remap_column_span(
  ref: string | undefined,
  remap: (col: number) => number | null,
): string | null {
  const match = COLUMN_SPAN_REF.exec(ref ?? "");
  const start_label = match?.[1];
  if (!match || !start_label) return null;
  const start = remap(labelToCol(start_label.toUpperCase()));
  const end = remap(labelToCol((match[3] ?? start_label).toUpperCase()));
  if (start === null || end === null) return null;
  const start_row = match[2] ?? "";
  const end_row = match[3] ? (match[4] ?? "") : start_row;
  return `${colToA1(start)}${start_row}:${colToA1(end)}${end_row}`;
}

/**
 * Carry a table's persisted filter and sort rules through a column insert or
 * delete. Rules on deleted columns are dropped, as Excel does; surviving
 * filter column indexes and sort-condition columns follow their columns.
 * `remap` maps an old absolute sheet column to its new one, or null if deleted.
 */
export function remapWorkbookTableRuleColumns(
  table: WorkbookTable,
  remap: (col: number) => number | null,
  newStart: number,
  newEnd: number,
): Pick<WorkbookTable, "autoFilter" | "sortState"> {
  const old_start = table.range.start.col;
  // Table-wide refs: map the old outer edges onto the new table edges.
  const edges = (col: number): number => (col <= old_start ? newStart : newEnd);
  const table_ref = (rule: WorkbookTableXmlElement): Record<string, string> => {
    const ref = remap_column_span(rule.attributes.ref, edges);
    return ref === null ? rule.attributes : { ...rule.attributes, ref };
  };

  const sort_state = (rule: WorkbookTableXmlElement): WorkbookTableXmlElement | undefined => {
    const children: WorkbookTableXmlElement[] = [];
    for (const condition of rule.children) {
      const ref = remap_column_span(condition.attributes.ref, remap);
      if (ref !== null) {
        children.push({ ...condition, attributes: { ...condition.attributes, ref } });
      }
    }

    return children.length > 0 ? { ...rule, attributes: table_ref(rule), children } : undefined;
  };

  let auto_filter: WorkbookTableXmlElement | undefined;
  if (table.autoFilter) {
    const children: WorkbookTableXmlElement[] = [];
    for (const child of table.autoFilter.children) {
      if (child.name === "sortState") {
        const remapped = sort_state(child);
        if (remapped) children.push(remapped);
        continue;
      }

      const col_id = Number(child.attributes.colId);
      // An unreadable colId cannot follow its column; drop it like a deleted one.
      if (!Number.isSafeInteger(col_id) || col_id < 0) continue;
      const moved = remap(old_start + col_id);
      if (moved === null) continue;
      children.push({
        ...child,
        attributes: { ...child.attributes, colId: `${moved - newStart}` },
      });
    }

    auto_filter = { ...table.autoFilter, attributes: table_ref(table.autoFilter), children };
  }

  const remapped_sort = table.sortState ? sort_state(table.sortState) : undefined;
  return {
    ...(auto_filter ? { autoFilter: auto_filter } : {}),
    ...(remapped_sort ? { sortState: remapped_sort } : {}),
  };
}

/**
 * Whether it has a row between header and totals, as every table in Excel does. Without one it
 * keeps its header: two people can each delete one of its last two rows.
 */
export function tableHasDataRow({ range, headerRow, totalsRow }: WorkbookTable): boolean {
  return range.end.row - range.start.row >= Number(headerRow) + Number(totalsRow);
}

function has_header_alone({ range, headerRow, totalsRow }: WorkbookTable): boolean {
  return headerRow && range.end.row - range.start.row === Number(totalsRow);
}

function are_different(texts: readonly string[]): boolean {
  return new Set(texts).size === texts.length;
}

/**
 * Whether a snapshot's table fits its sheet and the tables before it. For readers
 * without an engine, which decides for everything else and must not be laxer.
 */
export function tableFitsSnapshot(
  table: WorkbookTable,
  sheet: Pick<Sheet, "id" | "rowCount" | "columns">,
  before: readonly WorkbookTable[],
): boolean {
  const { start, end } = table.range;
  const name = formulaNameKey(table.name);

  return (
    validateWorkbookTableName(table.name).ok &&
    rangeInSheet(table.range, sheet) &&
    start.row <= end.row &&
    start.col <= end.col &&
    (tableHasDataRow(table) || has_header_alone(table)) &&
    table.columns.length === end.col - start.col + 1 &&
    are_different(table.columns.map((column) => column.id)) &&
    are_different(table.columns.map((column) => formulaNameKey(column.name))) &&
    !before.some(
      (other) =>
        other.id === table.id ||
        formulaNameKey(other.name) === name ||
        rangesIntersect(other.range, table.range),
    )
  );
}
