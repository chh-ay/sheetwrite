/*
 * PivotTables over the data model, read as model pivots. A pivot Sheetwrite
 * wrote comes back from its metadata, matched by name. A pivot Excel made is
 * read from its OLAP parts: the cache names each field by its hierarchy's
 * unique name (`[Sales].[Region]`) and each value by a measure
 * (`[Measures].[Total]`), explicit or the implicit one Excel makes for a
 * summary (`Sum of Amount`, x15 `aggregatedColumn`); report filters and
 * manual filters name OLAP members (`[Sales].[Region].&[East]`). A pivot
 * that uses anything the model pivot writer (model-pivot.ts) cannot write
 * back stays opaque, with the reason.
 */

import type {
  CellScalar,
  PivotAggregation,
  PivotDefinition,
  PivotFilter,
  PivotValueField,
  TableColumnRef,
  WorkbookSnapshot,
} from "@sheetwrite/core";

import { type CellRect, parseCellRect } from "../cell-reference.js";
import type { ExcelModelTables } from "../data-model.js";
import { serialIsoDate } from "../format.js";
import type { OpcPackage } from "../opc.js";
import type { PivotSheetCells } from "../pivot-cells.js";
import { SLICER_CACHE_REL, TIMELINE_CACHE_REL } from "../pivot-slicers.js";
import {
  PAGE_FILTER_COLUMN_WIDTH,
  PAGE_FILTER_GAP_ROWS,
  PAGE_FILTER_SEPARATOR,
  pivotStyle,
  type ReadPivot,
} from "../pivot.js";
import { isAbort, type XlsxCodecContext } from "../resources.js";
import {
  decodeXstring,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
  xmlLocalName,
} from "../xml.js";
import type { PivotFormulaValue } from "./model-formula.js";
import { type PivotModel, type PivotModelColumn, pivotModel } from "./model-pivot-model.js";
import { IMPLICIT_MEASURES } from "./model-pivot-plan.js";

/** The values pseudo-field on an axis. */
const VALUES_FIELD = -2;
/** The level of an attribute hierarchy's one level, below its (All) level 0. */
const ATTRIBUTE_LEVEL = "1";
/** The x15 extension of a cache hierarchy, whose `aggregatedColumn` marks an implicit measure. */
const CACHE_HIERARCHY_EXTENSION = "{B97F6D7D-B522-45F9-BDA1-12C45D357490}";
/** The summaries Excel's implicit measures make (see `IMPLICIT_MEASURES`). */
const IMPLICIT_AGGREGATIONS: readonly PivotAggregation[] = [
  "SUM",
  "AVERAGE",
  "MIN",
  "MAX",
  "COUNTA",
];

/**
 * The attributes of `pivotTableDefinition` the model pivot writer writes, with
 * the value it writes where it writes one; a pivot that sets another stays opaque.
 */
const TABLE_ATTRIBUTES: ReadonlyMap<string, string | undefined> = new Map([
  ["name", undefined],
  ["cacheId", undefined],
  ["applyNumberFormats", undefined],
  ["applyBorderFormats", undefined],
  ["applyFontFormats", undefined],
  ["applyPatternFormats", undefined],
  ["applyAlignmentFormats", undefined],
  ["applyWidthHeightFormats", undefined],
  ["dataCaption", "Values"],
  ["updatedVersion", undefined],
  ["minRefreshableVersion", undefined],
  ["createdVersion", undefined],
  ["useAutoFormatting", "1"],
  ["itemPrintTitles", undefined],
  ["indent", "0"],
  ["outline", "1"],
  ["outlineData", "1"],
  ["compact", "1"],
  ["compactData", "1"],
  ["multipleFieldFilters", undefined],
  ["rowGrandTotals", undefined],
  ["colGrandTotals", undefined],
  ["dataOnRows", undefined],
]);

/** The children of `pivotTableDefinition` a model pivot may have. */
const TABLE_CHILDREN = new Set([
  "location",
  "pivotFields",
  "rowFields",
  "rowItems",
  "colFields",
  "colItems",
  "pageFields",
  "dataFields",
  "pivotHierarchies",
  "pivotTableStyleInfo",
  "rowHierarchiesUsage",
  "colHierarchiesUsage",
  "extLst",
]);

/** The pivot table extensions Excel writes on every model pivot, and the x14 attributes it sets. */
const TABLE_EXTENSIONS = new Set([
  "{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}",
  "{E67621CE-5B39-4880-91FE-76760E9C1902}",
  "{747A6164-185A-40DC-8AA5-F01512510D54}",
]);
const X14_TABLE_ATTRIBUTES = new Set(["calculatedMembersInFilters", "hideValuesRow"]);

/** The attributes of a `pivotField` the writer writes, with the value it writes where it matters. */
const FIELD_ATTRIBUTES: ReadonlyMap<string, string | undefined> = new Map([
  ["axis", undefined],
  ["dataField", undefined],
  ["allDrilled", undefined],
  ["subtotalTop", undefined],
  ["showAll", undefined],
  ["dataSourceSort", undefined],
  ["defaultSubtotal", undefined],
  ["defaultAttributeDrillState", undefined],
  ["compact", "1"],
  ["outline", "1"],
]);

/** The attributes of a `pivotHierarchy` that only say where the field list may drag it. */
const HIERARCHY_DRAG_ATTRIBUTES = new Set([
  "dragToRow",
  "dragToCol",
  "dragToPage",
  "dragToData",
  "dragOff",
]);

/** The pivot body from `location`, and the cells around it its report filter rows take. */
function pivot_output(table: XmlElement): { body: CellRect; output: CellRect[] } | string {
  const location = xmlChild(table, "location");
  const body = location ? parseCellRect(xmlAttribute(location, "ref") ?? "") : undefined;
  if (!location || !body) return "its location is missing";
  const pages = Number(xmlAttribute(location, "rowPageCount") ?? 0);
  const output: CellRect[] = [body];
  // Report filter rows sit above the body, with a blank row under them.
  if (Number.isSafeInteger(pages) && pages > 0 && body.r0 > pages) {
    output.push({
      r0: body.r0 - PAGE_FILTER_GAP_ROWS - pages,
      c0: body.c0,
      r1: body.r0 - PAGE_FILTER_GAP_ROWS - 1,
      c1: body.c0 + PAGE_FILTER_COLUMN_WIDTH - PAGE_FILTER_SEPARATOR - 1,
    });
  }
  return { body, output };
}

/** One part of an MDX unique name: a bracketed name, or a member key after `&`. */
interface NamePart {
  readonly text: string;
  readonly isKey: boolean;
}

/** The parts of an MDX unique name, `]` undoubled: `[Sales].[Region].&[East]`. */
function name_parts(unique: string): NamePart[] | undefined {
  const parts: NamePart[] = [];
  let at = 0;
  while (at < unique.length) {
    if (parts.length > 0) {
      if (unique[at] !== ".") return undefined;
      at += 1;
    }
    const is_key = unique[at] === "&";
    if (is_key) at += 1;
    if (unique[at] !== "[") return undefined;
    at += 1;
    let text = "";
    for (;;) {
      const close = unique.indexOf("]", at);
      if (close < 0) return undefined;
      text += unique.slice(at, close);
      at = close + 1;
      if (unique[at] !== "]") break;
      text += "]";
      at += 1;
    }
    parts.push({ text, isKey: is_key });
  }
  return parts;
}

function decoded_attribute(element: XmlElement | undefined, name: string): string | undefined {
  const value = element === undefined ? undefined : xmlAttribute(element, name);
  return value === undefined ? undefined : decodeXstring(value);
}

function children_of(
  parent: XmlElement,
  collection: string,
  element: string,
): readonly XmlElement[] {
  return xmlChildren(xmlChild(parent, collection) ?? parent, element);
}

/** The first attribute of `element` outside `allowed`, or with a value other than the one allowed. */
function unwritten_attribute(
  element: XmlElement,
  allowed: ReadonlyMap<string, string | undefined>,
): string | undefined {
  for (const [name, value] of Object.entries(element.attributes)) {
    if (name.includes(":") || name === "xmlns") continue;
    if (!allowed.has(name)) return name;
    const written = allowed.get(name);
    if (written !== undefined && value !== written) return name;
  }
  return undefined;
}

/** Why the table's own settings keep it opaque: settings, parts or extensions the writer drops. */
function table_blocker(table: XmlElement): string | undefined {
  const attribute = unwritten_attribute(table, TABLE_ATTRIBUTES);
  if (attribute !== undefined) return `it sets ${attribute}`;
  for (const child of table.children) {
    const name = xmlLocalName(child.name);
    if (!TABLE_CHILDREN.has(name)) return `it has ${name}`;
  }
  for (const extension of children_of(table, "extLst", "ext")) {
    const uri = xmlAttribute(extension, "uri") ?? "";
    if (!TABLE_EXTENSIONS.has(uri)) return `it has the extension ${uri}`;
    for (const child of extension.children) {
      if (xmlLocalName(child.name) !== "pivotTableDefinition") continue;
      if (child.children.length > 0) return "it has x14 table settings";
      for (const name of Object.keys(child.attributes)) {
        if (!name.includes(":") && name !== "xmlns" && !X14_TABLE_ATTRIBUTES.has(name)) {
          return `it sets ${name}`;
        }
      }
    }
  }
  for (const field of children_of(table, "pivotFields", "pivotField")) {
    const field_attribute = unwritten_attribute(field, FIELD_ATTRIBUTES);
    if (field_attribute !== undefined) return `a field sets ${field_attribute}`;
    if (field.children.some((child) => xmlLocalName(child.name) !== "items")) {
      return "a field has settings beyond its items";
    }
  }
  return undefined;
}

/** Why the cache keeps its pivots opaque: a source other than the model, or MDX the writer drops. */
function cache_blocker(cache: XmlElement, model: PivotModel): string | undefined {
  const source = xmlChild(cache, "cacheSource");
  const connection = source === undefined ? undefined : xmlAttribute(source, "connectionId");
  if (connection === undefined || !model.connections.has(connection)) {
    return "it reads an external data source";
  }
  if (xmlChild(cache, "calculatedMembers")) return "it uses calculated members";
  if (xmlChild(cache, "tupleCache")) return "it uses named sets";
  return undefined;
}

/** The text of a shared item, the member caption an OLAP cache lists. */
function shared_item_text(item: XmlElement | undefined): string | undefined {
  if (item === undefined || xmlLocalName(item.name) === "m") return undefined;
  return decoded_attribute(item, "v");
}

/** The keys a value has as an OLAP member: its text, and a date's `xsd:dateTime`. */
function member_keys(value: CellScalar): string[] {
  if (value === null) return [""];
  if (typeof value === "number") return [String(value), serialIsoDate(value)];
  if (typeof value === "boolean") return [value ? "True" : "False"];
  return [value.toLowerCase()];
}

/** Reads one Excel model pivot against the model. */
class ExcelPivotReader {
  private readonly hierarchies: readonly XmlElement[];
  private readonly cache_fields: readonly XmlElement[];
  private readonly fields: TableColumnRef[] = [];
  private readonly field_names: string[] = [];
  private readonly used_tables = new Set<string>();

  constructor(
    private readonly table: XmlElement,
    cache: XmlElement,
    private readonly model: PivotModel,
  ) {
    this.hierarchies = children_of(cache, "cacheHierarchies", "cacheHierarchy");
    this.cache_fields = children_of(cache, "cacheFields", "cacheField");
  }

  /** The hierarchy a cache field shows. */
  private hierarchy_of(cache_field: XmlElement | undefined): XmlElement | undefined {
    if (cache_field === undefined) return undefined;
    return this.hierarchies[Number(xmlAttribute(cache_field, "hierarchy") ?? 0)];
  }

  /** The model column of an attribute hierarchy (`[Table].[Column]`). */
  private hierarchy_column(hierarchy: XmlElement | undefined): PivotModelColumn | string {
    const parts = name_parts(decoded_attribute(hierarchy, "uniqueName") ?? "");
    const [table, column] = parts ?? [];
    if (
      hierarchy === undefined ||
      !xmlBoolean(xmlAttribute(hierarchy, "attribute")) ||
      parts?.length !== 2 ||
      table === undefined ||
      column === undefined ||
      table.isKey ||
      column.isKey
    ) {
      return "it uses a hierarchy that is not a column";
    }
    return (
      this.model.column(table.text, column.text) ??
      `it names ${table.text}[${column.text}], which Sheetwrite did not import`
    );
  }

  /** The source field index of a model column, added on first use. */
  private field_index(column: PivotModelColumn): number {
    const { table, column: id } = column.ref;
    const known = this.fields.findIndex((field) => field.table === table && field.column === id);
    if (known >= 0) return known;
    this.fields.push(column.ref);
    this.field_names.push(column.name);
    this.used_tables.add(table);
    return this.fields.length - 1;
  }

  /** The source field of an axis or report filter field, by cache field index. */
  private axis_field(index: number): number | string {
    const cache_field = this.cache_fields[index];
    if (cache_field === undefined || xmlAttribute(cache_field, "level") !== ATTRIBUTE_LEVEL) {
      return "it uses a hierarchy level that is not a column";
    }
    const column = this.hierarchy_column(this.hierarchy_of(cache_field));
    return typeof column === "string" ? column : this.field_index(column);
  }

  /** The value a member key names among the values `field` holds. */
  private async member_value(field: number, key: string): Promise<CellScalar | undefined> {
    const ref = this.fields[field];
    const values = ref === undefined ? undefined : await this.model.values(ref);
    const wanted = key.toLowerCase();
    return values?.find((value) =>
      member_keys(value).some((candidate) => candidate.toLowerCase() === wanted),
    );
  }

  private async keep_list(field: number, keys: readonly string[]): Promise<CellScalar[] | string> {
    const kept: CellScalar[] = [];
    for (const key of keys) {
      const value = await this.member_value(field, key);
      if (value === undefined) return "its filter keeps an item Sheetwrite cannot read";
      kept.push(value);
    }
    return kept.length === 0 ? "it filters out every value" : kept;
  }

  /** The manual filter of a row or column field: the items marked selected (`s`), if any. */
  private async axis_filter(
    cache_index: number,
    field: number,
  ): Promise<PivotFilter | string | undefined> {
    const pivot_field = children_of(this.table, "pivotFields", "pivotField")[cache_index];
    const items = pivot_field === undefined ? [] : children_of(pivot_field, "items", "item");
    const cache_field = this.cache_fields[cache_index];
    const shared = (cache_field && xmlChild(cache_field, "sharedItems"))?.children ?? [];
    const selected: string[] = [];
    for (const item of items) {
      if (xmlAttribute(item, "t") !== undefined) continue;
      if (xmlBoolean(xmlAttribute(item, "h"))) return "it hides items";
      if (xmlAttribute(item, "sd") !== undefined && !xmlBoolean(xmlAttribute(item, "sd"))) {
        return "it collapses items";
      }
      if (!xmlBoolean(xmlAttribute(item, "s"))) continue;
      const text = shared_item_text(shared[Number(xmlAttribute(item, "x"))]);
      if (text === undefined) return "its filter keeps an item Sheetwrite cannot read";
      selected.push(text);
    }
    if (selected.length === 0) return undefined;
    const kept = await this.keep_list(field, selected);
    return typeof kept === "string" ? kept : { field, values: kept };
  }

  /** A report filter: one member, the members a multiple selection keeps, or every value at (All). */
  private async page_filter(page: XmlElement, field: number): Promise<PivotFilter | string> {
    const parts = name_parts(decoded_attribute(page, "name") ?? "");
    const last = parts?.at(-1);
    if (parts?.length !== 3 || last === undefined) return "a report filter names a level";
    if (last.isKey) {
      const kept = await this.keep_list(field, [last.text]);
      return typeof kept === "string" ? kept : { field, values: kept };
    }
    const hierarchy = children_of(this.table, "pivotHierarchies", "pivotHierarchy")[
      Number(xmlAttribute(page, "hier") ?? -1)
    ];
    const members = hierarchy === undefined ? [] : children_of(hierarchy, "members", "member");
    if (members.length > 0) {
      const keys: string[] = [];
      for (const member of members) {
        const key = name_parts(decoded_attribute(member, "name") ?? "")?.at(-1);
        if (key === undefined || !key.isKey) return "a report filter keeps a level";
        keys.push(key.text);
      }
      const kept = await this.keep_list(field, keys);
      return typeof kept === "string" ? kept : { field, values: kept };
    }
    const ref = this.fields[field];
    const all = ref === undefined ? undefined : await this.model.values(ref);
    return all === undefined || all.length === 0
      ? "a report filter shows every item of a column Sheetwrite does not hold"
      : { field, values: [...all] };
  }

  /** Why a pivot hierarchy carries more than the writer writes. */
  private hierarchy_blocker(page_hierarchies: ReadonlySet<number>): string | undefined {
    const list = children_of(this.table, "pivotHierarchies", "pivotHierarchy");
    for (const [index, hierarchy] of list.entries()) {
      for (const name of Object.keys(hierarchy.attributes)) {
        if (HIERARCHY_DRAG_ATTRIBUTES.has(name)) continue;
        if (name === "multipleItemSelectionAllowed" && page_hierarchies.has(index)) continue;
        return `a field sets ${name}`;
      }
      for (const child of hierarchy.children) {
        if (xmlLocalName(child.name) !== "members" || !page_hierarchies.has(index)) {
          return "a field has settings beyond its members";
        }
      }
    }
    return undefined;
  }

  /** The values: explicit measures, and the summaries Excel's implicit measures make. */
  private values(): { values: PivotValueField[]; formulas: PivotFormulaValue[] } | string {
    const values: PivotValueField[] = [];
    const formulas: PivotFormulaValue[] = [];
    for (const data of children_of(this.table, "dataFields", "dataField")) {
      const show_as = xmlAttribute(data, "showDataAs");
      if (show_as !== undefined && show_as !== "normal") {
        return "a value shows its values as a calculation";
      }
      if (Number(xmlAttribute(data, "numFmtId") ?? 0) !== 0)
        return "a value has its own number format";
      const hierarchy = this.hierarchy_of(this.cache_fields[Number(xmlAttribute(data, "fld"))]);
      const [dimension, measure] =
        name_parts(decoded_attribute(hierarchy, "uniqueName") ?? "") ?? [];
      if (hierarchy === undefined || dimension?.text !== "Measures" || measure === undefined) {
        return "a value is not a measure";
      }
      const shown = decoded_attribute(data, "name");
      formulas.push({ measure: measure.text, captions: [shown ?? measure.text] });
      const aggregated = this.aggregated_column(hierarchy);
      if (aggregated === undefined) {
        const id = this.model.measure(measure.text);
        if (id === undefined)
          return `a value names measure ${measure.text}, which Sheetwrite did not import`;
        values.push({
          measure: id,
          ...(shown !== undefined && shown !== measure.text ? { name: shown } : {}),
        });
        continue;
      }
      const column = this.hierarchy_column(this.hierarchies[aggregated]);
      if (typeof column === "string") return column;
      // A sum is Excel's default subtotal, which it leaves out.
      const written = xmlAttribute(data, "subtotal");
      const subtotal = written === "sum" ? undefined : written;
      const aggregation = IMPLICIT_AGGREGATIONS.find(
        (candidate) => IMPLICIT_MEASURES[candidate]?.subtotal === subtotal,
      );
      const prefix = aggregation === undefined ? undefined : IMPLICIT_MEASURES[aggregation]?.prefix;
      // The implicit measure's name says what it computes; Distinct Count of … has a count subtotal.
      if (
        aggregation === undefined ||
        prefix === undefined ||
        !measure.text.startsWith(`${prefix} `)
      ) {
        return `a value summarizes a column as ${measure.text}`;
      }
      const caption = `${prefix} ${column.name}`;
      values.push({
        field: this.field_index(column),
        aggregation,
        ...(shown !== undefined && shown !== caption ? { name: shown } : {}),
      });
    }
    return { values, formulas };
  }

  /** The hierarchy index of the column an implicit measure aggregates, from its x15 extension. */
  private aggregated_column(hierarchy: XmlElement): number | undefined {
    for (const extension of children_of(hierarchy, "extLst", "ext")) {
      if (xmlAttribute(extension, "uri") !== CACHE_HIERARCHY_EXTENSION) continue;
      const column = xmlAttribute(
        xmlChild(extension, "cacheHierarchy") ?? extension,
        "aggregatedColumn",
      );
      if (column !== undefined) return Number(column);
    }
    return undefined;
  }

  /**
   * The base table: one from which every table the pivot uses is reached by
   * following active relationships to their one sides, preferring a used one.
   */
  private base_table(measure_tables: readonly string[]): string | undefined {
    const reaches = (start: string, wanted: ReadonlySet<string>): boolean => {
      const reached = new Set([start]);
      for (let queue = [start]; queue.length > 0;) {
        queue = queue
          .flatMap((table) => this.model.lookups(table))
          .filter((table) => {
            if (reached.has(table)) return false;
            reached.add(table);
            return true;
          });
      }
      return [...wanted].every((table) => reached.has(table));
    };
    for (const wanted of [new Set([...this.used_tables, ...measure_tables]), this.used_tables]) {
      const candidates = [...wanted, ...this.model.tables];
      const base = candidates.find((table) => reaches(table, wanted));
      if (base !== undefined) return base;
    }
    return undefined;
  }

  async read(): Promise<ReadPivot | string> {
    const name = decoded_attribute(this.table, "name") ?? "";
    if (name === "") return "it has no name";
    const blocker = table_blocker(this.table);
    if (blocker !== undefined) return blocker;
    const placed = pivot_output(this.table);
    if (typeof placed === "string") return placed;

    const row_fields = children_of(this.table, "rowFields", "field").map((field) =>
      Number(xmlAttribute(field, "x")),
    );
    const column_fields = children_of(this.table, "colFields", "field").map((field) =>
      Number(xmlAttribute(field, "x")),
    );
    const values_axis = row_fields.includes(VALUES_FIELD) ? row_fields : column_fields;
    if (values_axis.includes(VALUES_FIELD) && values_axis.at(-1) !== VALUES_FIELD) {
      return "it places Σ Values before a field";
    }
    const rows: number[] = [];
    const columns: number[] = [];
    const filters: PivotFilter[] = [];
    for (const [axis, list] of [
      [rows, row_fields],
      [columns, column_fields],
    ] as const) {
      for (const cache_index of list) {
        if (cache_index === VALUES_FIELD) continue;
        const field = this.axis_field(cache_index);
        if (typeof field === "string") return field;
        axis.push(field);
        const filter = await this.axis_filter(cache_index, field);
        if (typeof filter === "string") return filter;
        if (filter !== undefined) filters.push(filter);
      }
    }
    // Outer fields show subtotals; Excel's model pivots show none (`defaultSubtotal="0"`),
    // which is all the model pivot writer writes.
    const nested = rows.length > 1 || columns.length > 1;
    const pivot_fields = children_of(this.table, "pivotFields", "pivotField");
    const subtotals_shown = [...row_fields, ...column_fields].some((cache_index) => {
      const pivot_field = pivot_fields[cache_index];
      return pivot_field !== undefined && xmlAttribute(pivot_field, "defaultSubtotal") !== "0";
    });
    if (nested && subtotals_shown) return "it shows subtotals";
    const pages = children_of(this.table, "pageFields", "pageField");
    const page_hierarchies = new Set(pages.map((page) => Number(xmlAttribute(page, "hier") ?? -1)));
    const hierarchy_blocker = this.hierarchy_blocker(page_hierarchies);
    if (hierarchy_blocker !== undefined) return hierarchy_blocker;
    for (const page of pages) {
      const field = this.axis_field(Number(xmlAttribute(page, "fld")));
      if (typeof field === "string") return field;
      const filter = await this.page_filter(page, field);
      if (typeof filter === "string") return filter;
      filters.push(filter);
    }
    const read_values = this.values();
    if (typeof read_values === "string") return read_values;
    const measure_tables = read_values.values.flatMap((value) => {
      const home = "measure" in value ? this.model.measureTable(value.measure) : undefined;
      return home === undefined ? [] : [home];
    });
    const base = this.base_table(measure_tables);
    if (base === undefined) return "its fields are not joined by relationships";

    const { body, output } = placed;
    const above = pages.length > 0 ? pages.length + PAGE_FILTER_GAP_ROWS : 0;
    // Excel writes the bottom Grand Total row as rowGrandTotals, the right column as colGrandTotals.
    const row_totals = xmlAttribute(this.table, "rowGrandTotals");
    const column_totals = xmlAttribute(this.table, "colGrandTotals");
    const pivot: PivotDefinition = {
      id: "",
      name,
      source: { model: { table: base, fields: this.fields } },
      anchor: { row: body.r0 >= above ? body.r0 - above : body.r0, col: body.c0 },
      rows,
      columns,
      values: read_values.values,
      ...(filters.length > 0 ? { filters } : {}),
      ...(row_totals !== undefined && !xmlBoolean(row_totals) ? { rowTotals: false } : {}),
      ...(column_totals !== undefined && !xmlBoolean(column_totals) ? { columnTotals: false } : {}),
      ...(row_fields.includes(VALUES_FIELD) ? { valuesOnRows: true } : {}),
      ...(nested ? { subtotals: false } : {}),
      ...pivotStyle(xmlChild(this.table, "pivotTableStyleInfo")),
    };
    return { pivot, body, output, values: read_values.formulas };
  }
}

/**
 * A pivot over the data model that Sheetwrite wrote, from its metadata
 * matched by name, with its body from the location Excel or Sheetwrite rendered.
 */
function saved_pivot(
  table: XmlElement,
  cache: XmlElement,
  meta: PivotDefinition,
): ReadPivot | string {
  const placed = pivot_output(table);
  if (typeof placed === "string") return placed;
  const { savedOutput: _saved, ...pivot } = meta;
  // Each value's model measure, which Excel's GETPIVOTDATA names: a data
  // field's `fld` indexes the cache fields, which an OLAP cache names by the
  // hierarchy's unique name (`[Measures].[Total]`).
  const cache_fields = children_of(cache, "cacheFields", "cacheField");
  const values = children_of(table, "dataFields", "dataField").flatMap((field) => {
    const unique = decoded_attribute(cache_fields[Number(xmlAttribute(field, "fld"))], "name");
    const [dimension, measure] = name_parts(unique ?? "") ?? [];
    if (dimension?.text !== "Measures" || measure === undefined) return [];
    const shown = decoded_attribute(field, "name");
    return [{ measure: measure.text, captions: [shown ?? measure.text] }];
  });
  return { pivot, ...placed, ...(values.length === meta.values.length ? { values } : {}) };
}

/**
 * The PivotTables slicers and timelines filter, by the `sheetId` of their
 * sheet and their name, as the slicer and timeline caches list them.
 */
async function sliced_pivots(
  package_file: OpcPackage,
  context: XlsxCodecContext,
): Promise<Set<string>> {
  const sliced = new Set<string>();
  for (const relationship of package_file.relationships(package_file.officeDocumentPart())) {
    const is_filter_cache =
      relationship.type === SLICER_CACHE_REL || relationship.type === TIMELINE_CACHE_REL;
    if (relationship.external || !is_filter_cache) continue;
    if (!package_file.archive.has(relationship.target)) continue;
    let root: XmlElement;
    try {
      root = parseXml(
        await package_file.readBytes(relationship.target),
        relationship.target,
        context,
      );
    } catch (error) {
      // The slicer reader reports a malformed cache and drops its slicers.
      if (error instanceof TypeError && !isAbort(context, error)) continue;
      throw error;
    }
    for (const pivot of children_of(root, "pivotTables", "pivotTable")) {
      sliced.add(
        `${xmlAttribute(pivot, "tabId") ?? ""}\u0000${decoded_attribute(pivot, "name") ?? ""}`,
      );
    }
  }
  return sliced;
}

/** What reading the model pivots of a workbook needs from it. */
export interface ModelPivotWorkbook {
  readonly packageFile: OpcPackage;
  readonly snapshot: WorkbookSnapshot;
  /** Excel's data model tables, when the file has Excel's data model. */
  readonly modelTables: ExcelModelTables | undefined;
  /** `sheetIds[i]` is the `sheetId` of `snapshot.sheets[i]`, which slicer caches name. */
  readonly sheetIds: readonly string[];
  /** The cells of `snapshot.sheets[i]`; the snapshot has none yet. */
  cellsOf(index: number): PivotSheetCells;
}

/** Reads the pivots over the data model of one workbook. */
export interface ModelPivotReader {
  /**
   * A pivot over the data model on sheet `sheet` (an index into the
   * snapshot's sheets): Sheetwrite's own, from the model pivots of the
   * sheet's metadata not yet matched, or Excel's, from its OLAP parts; the
   * reason it stays opaque otherwise.
   */
  read(
    table: XmlElement,
    cache: XmlElement,
    sheet: number,
    saved: readonly PivotDefinition[],
    matched: ReadonlySet<PivotDefinition>,
  ): Promise<ReadPivot | string>;
}

export async function modelPivotReader(
  workbook: ModelPivotWorkbook,
  context: XlsxCodecContext,
): Promise<ModelPivotReader> {
  const {
    packageFile: package_file,
    snapshot,
    modelTables: model_tables,
    sheetIds: sheet_ids,
  } = workbook;
  const model =
    model_tables === undefined
      ? undefined
      : pivotModel(
          snapshot,
          model_tables,
          (index) => workbook.cellsOf(index),
          package_file,
          context,
        );
  const sliced =
    model === undefined ? new Set<string>() : await sliced_pivots(package_file, context);
  return {
    async read(table, cache, sheet, saved, matched) {
      const name = decoded_attribute(table, "name") ?? "";
      const meta = saved.find(
        (candidate) =>
          !matched.has(candidate) && "model" in candidate.source && candidate.name === name,
      );
      if (meta) return saved_pivot(table, cache, meta);
      if (model === undefined) return "it reads a data model that Sheetwrite does not import";
      if (sliced.has(`${sheet_ids[sheet] ?? ""}\u0000${name}`)) {
        return "a slicer or timeline filters it";
      }
      const blocker = cache_blocker(cache, model);
      if (blocker !== undefined) return blocker;
      return new ExcelPivotReader(table, cache, model).read();
    },
  };
}
