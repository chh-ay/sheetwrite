/*
 * A pivot over the data model as Excel writes it: an OLAP pivot cache over
 * the model connection and a pivot table over that cache (ECMA-376 Part 1,
 * 18.10; [MS-XLSX] 2.2.4 for the x14 and x15 extensions). The cache lists
 * every column of the model as a hierarchy, then the measures, as Excel does,
 * so the field list in Excel shows the whole model.
 *
 * Like the other native pivots (pivot.ts), the cache has no records and
 * refreshes on load, and the table lists no items: Excel lays the pivot out
 * from the model when it opens the file. The element sets and attribute
 * values are Excel 16.0.20625's own; ECMA-376 leaves most OLAP choices to
 * the application.
 */

import type { PivotDefinition } from "@sheetwrite/core";

import { escapeXml, encodeXstring } from "../xml.js";
import type { ModelColumnType, ModelNames } from "./model-names.js";

const MAIN_NS = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONSHIPS_NS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const X14_NS = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const X15_NS = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
/** The level index of a measure's cache field. */
const MEASURE_LEVEL = 32767;
/** The values pseudo-field on an axis. */
const VALUES_FIELD = -2;

/** `memberValueDatatype` of each column type: the OLE DB type of its members. */
const MEMBER_TYPES: Readonly<Record<ModelColumnType, number>> = {
  text: 130,
  wholeNumber: 20,
  decimalNumber: 5,
  date: 7,
  boolean: 11,
};

/** A model column a pivot field shows, by position in the model. */
export interface ModelPivotField {
  readonly table: number;
  readonly column: number;
}

/** A value of a model pivot: a measure of the model, explicit or implicit, by name. */
export interface ModelPivotValue {
  readonly measure: string;
  /** The caption a data field shows instead of the measure's name. */
  readonly caption?: string;
  /** The names GETPIVOTDATA knows the value by in Sheetwrite: the caption it shows first. */
  readonly captions: readonly string[];
  /** Whether the measure is one Excel made for the pivot (Sum of …), hidden in the field list. */
  readonly implicit: boolean;
  /** The data field's `subtotal`, which Excel writes for an implicit measure other than a sum. */
  readonly subtotal?: string;
}

/** One model pivot: its definition with fields and values resolved against the model. */
export interface ModelPivot {
  readonly pivot: PivotDefinition;
  /** The model column of each source field of the definition. */
  readonly fields: readonly ModelPivotField[];
  readonly values: readonly ModelPivotValue[];
  /** For each report filter field, the items it shows, or undefined for all items. */
  readonly pages: ReadonlyMap<number, readonly (string | number)[] | undefined>;
  /** For each row or column field with a manual filter, the items it keeps. */
  readonly kept: ReadonlyMap<number, readonly (string | number)[]>;
}

/** A hierarchy of the cache: a model column or a measure. */
interface Hierarchy {
  readonly uniqueName: string;
  readonly caption: string;
  readonly kind: "column" | "measure" | "hidden" | "implicit";
  readonly table: string;
  readonly type?: ModelColumnType;
  /** The hierarchy index of the column an implicit measure aggregates. */
  readonly aggregatedColumn?: number;
}

function bracket(name: string): string {
  return `[${name.replaceAll("]", "]]")}]`;
}

function attribute(value: string): string {
  return escapeXml(encodeXstring(value));
}

/** The order Excel gives the cache's dimensions and measure groups: by name, ignoring case. */
function by_name(left: string, right: string): number {
  return left.toLowerCase().localeCompare(right.toLowerCase(), "en-US");
}

/** Every hierarchy of the model, in Excel's order. */
function hierarchies(model: ModelNames): Hierarchy[] {
  const list: Hierarchy[] = [];
  const tables = model.tables.map((table, index) => ({ table, index }));
  for (const { table } of [...tables].sort((left, right) =>
    by_name(left.table.name, right.table.name),
  )) {
    for (const column of table.columns) {
      list.push({
        uniqueName: `${bracket(table.name)}.${bracket(column.name)}`,
        caption: column.name,
        kind: "column",
        table: table.name,
        type: column.type,
      });
    }
  }
  for (const measure of model.measures) {
    list.push({
      uniqueName: `[Measures].${bracket(measure.name)}`,
      caption: measure.name,
      kind: "measure",
      table: model.tables[measure.table]?.name ?? "",
    });
  }
  for (const table of model.tables) {
    list.push({
      uniqueName: `[Measures].${bracket(`__XL_Count ${table.name}`)}`,
      caption: `__XL_Count ${table.name}`,
      kind: "hidden",
      table: table.name,
    });
  }
  list.push({
    uniqueName: "[Measures].[__No measures defined]",
    caption: "__No measures defined",
    kind: "hidden",
    table: "",
  });
  for (const measure of model.implicitMeasures ?? []) {
    const table = model.tables[measure.table];
    const column = table?.columns[measure.column]?.name ?? "";
    const aggregated = list.findIndex(
      (entry) => entry.uniqueName === `${bracket(table?.name ?? "")}.${bracket(column)}`,
    );
    list.push({
      uniqueName: `[Measures].${bracket(measure.name)}`,
      caption: measure.name,
      kind: "implicit",
      table: table?.name ?? "",
      aggregatedColumn: aggregated,
    });
  }
  return list;
}

/** The cache fields of a pivot: its axis fields, then its values, with their hierarchies. */
interface CacheField {
  readonly hierarchy: number;
  readonly axis: "axisRow" | "axisCol" | "axisPage" | undefined;
  /** The pivot's source field for an axis field. */
  readonly source?: number;
}

function cache_fields(
  model: ModelNames,
  pivot: ModelPivot,
  list: readonly Hierarchy[],
): CacheField[] {
  const fields: CacheField[] = [];
  const column_hierarchy = (source: number): number => {
    const field = pivot.fields[source];
    const table = field === undefined ? undefined : model.tables[field.table];
    const column = field === undefined ? undefined : table?.columns[field.column];
    return list.findIndex(
      (entry) =>
        entry.uniqueName === `${bracket(table?.name ?? "")}.${bracket(column?.name ?? "")}`,
    );
  };
  const definition = pivot.pivot;
  for (const source of definition.rows)
    fields.push({ hierarchy: column_hierarchy(source), axis: "axisRow", source });
  for (const source of definition.columns)
    fields.push({ hierarchy: column_hierarchy(source), axis: "axisCol", source });
  for (const source of pivot.pages.keys())
    fields.push({ hierarchy: column_hierarchy(source), axis: "axisPage", source });
  for (const value of pivot.values) {
    const hierarchy = list.findIndex(
      (entry) => entry.uniqueName === `[Measures].${bracket(value.measure)}`,
    );
    fields.push({ hierarchy, axis: undefined });
  }
  return fields;
}

/** Each dimension reachable from each table, by name: the cache's measure group maps. */
function maps_xml(
  model: ModelNames,
  dimensions: readonly string[],
  groups: readonly string[],
): string[] {
  const maps: string[] = [];
  for (const [group_index, group] of groups.entries()) {
    const start = model.tables.findIndex((table) => table.name === group);
    const reached = new Set([start]);
    for (let queue = [start]; queue.length > 0;) {
      const next: number[] = [];
      for (const table of queue) {
        for (const relationship of model.relationships) {
          if (!relationship.active || relationship.fromTable !== table) continue;
          if (reached.has(relationship.toTable)) continue;
          reached.add(relationship.toTable);
          next.push(relationship.toTable);
        }
      }
      queue = next;
    }
    const indices = [...reached]
      .map((table) => dimensions.indexOf(model.tables[table]?.name ?? ""))
      .sort((left, right) => left - right);
    for (const dimension of indices)
      maps.push(`<map measureGroup="${group_index}" dimension="${dimension}"/>`);
  }
  return maps;
}

function hierarchy_xml(entry: Hierarchy, index: number, fields: readonly CacheField[]): string {
  const used = fields.flatMap((field, field_index) =>
    field.hierarchy === index ? [field_index] : [],
  );
  if (entry.kind === "column") {
    const dimension = bracket(entry.table);
    const usage =
      used.length > 0
        ? ` count="${used.length + 1}" memberValueDatatype="${MEMBER_TYPES[entry.type ?? "text"]}" unbalanced="0"><fieldsUsage count="${used.length + 1}"><fieldUsage x="-1"/>${used.map((field) => `<fieldUsage x="${field}"/>`).join("")}</fieldsUsage></cacheHierarchy>`
        : ` count="0" memberValueDatatype="${MEMBER_TYPES[entry.type ?? "text"]}" unbalanced="0"/>`;
    return `<cacheHierarchy uniqueName="${attribute(entry.uniqueName)}" caption="${attribute(entry.caption)}" attribute="1"${entry.type === "date" ? ' time="1"' : ""} defaultMemberUniqueName="${attribute(`${entry.uniqueName}.[All]`)}" allUniqueName="${attribute(`${entry.uniqueName}.[All]`)}" dimensionUniqueName="${attribute(dimension)}" displayFolder=""${usage}`;
  }
  const group = entry.table === "" ? "" : ` measureGroup="${attribute(entry.table)}"`;
  const hidden = entry.kind === "measure" ? "" : ' hidden="1"';
  const one_field = used.length > 0 ? ' oneField="1"' : "";
  const usage =
    used.length > 0 ? `<fieldsUsage count="1"><fieldUsage x="${used[0]}"/></fieldsUsage>` : "";
  const extension =
    entry.kind === "implicit"
      ? `<extLst><ext uri="{B97F6D7D-B522-45F9-BDA1-12C45D357490}" xmlns:x15="${X15_NS}"><x15:cacheHierarchy aggregatedColumn="${entry.aggregatedColumn ?? -1}"/></ext></extLst>`
      : "";
  const body = usage + extension;
  return `<cacheHierarchy uniqueName="${attribute(entry.uniqueName)}" caption="${attribute(entry.caption)}" measure="1" displayFolder=""${group} count="0"${one_field}${hidden}${body ? `>${body}</cacheHierarchy>` : "/>"}`;
}

/** The parts of a model pivot; the writer numbers the cache and places the table. */
export interface ModelPivotParts {
  /** The pivot cache definition, given the x14 cache ID that slicers name. */
  cache(): string;
  /** The pivot table definition, given its cache ID and its `<location>` attributes. */
  table(cacheId: number, location: string): string;
}

/**
 * The OLAP cache and table of a model pivot over the model connection
 * `connectionId`. `rowLabels`, the items of its one row field as its current
 * output shows them, give Excel its layout: Excel lays the table out from
 * `<rowItems>` and `<colItems>` until it refreshes, and its GETPIVOTDATA
 * shows #REF! over a table without them.
 */
export function modelPivotParts(
  model: ModelNames,
  pivot: ModelPivot,
  connectionId: number,
  rowLabels?: readonly string[],
): ModelPivotParts {
  const list = hierarchies(model);
  const fields = cache_fields(model, pivot, list);
  const items = fields.map((field, index) => field_items(pivot, field, index, rowLabels));
  const dimensions = [...model.tables.map((table) => table.name), "Measures"].sort(by_name);
  const groups = model.tables.map((table) => table.name).sort(by_name);
  const field_name = (field: CacheField): string => {
    const entry = list[field.hierarchy];
    return field.axis === undefined
      ? (entry?.uniqueName ?? "")
      : `${entry?.uniqueName ?? ""}.${bracket(entry?.caption ?? "")}`;
  };
  const cache = (): string => {
    const cache_fields_xml = fields.map((field, index) => {
      const entry = list[field.hierarchy];
      const name = attribute(field_name(field));
      const caption = attribute(entry?.caption ?? "");
      if (field.axis === undefined) {
        return `<cacheField name="${name}" caption="${caption}" numFmtId="0" hierarchy="${field.hierarchy}" level="${MEASURE_LEVEL}"/>`;
      }
      const listed = items[index];
      const shared =
        listed === undefined
          ? '<sharedItems containsSemiMixedTypes="0" containsNonDate="0" containsString="0"/>'
          : `<sharedItems count="${listed.labels.length}">${listed.labels.map((label) => `<s v="${attribute(label)}"/>`).join("")}</sharedItems>`;
      return `<cacheField name="${name}" caption="${caption}" numFmtId="0" hierarchy="${field.hierarchy}" level="1">${shared}</cacheField>`;
    });
    const dimension_xml = dimensions.map((name) =>
      name === "Measures"
        ? '<dimension measure="1" name="Measures" uniqueName="[Measures]" caption="Measures"/>'
        : `<dimension name="${attribute(name)}" uniqueName="${attribute(bracket(name))}" caption="${attribute(name)}"/>`,
    );
    const group_xml = groups.map(
      (name) => `<measureGroup name="${attribute(name)}" caption="${attribute(name)}"/>`,
    );
    const maps = maps_xml(model, dimensions, groups);
    return (
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
      `<pivotCacheDefinition xmlns="${MAIN_NS}" xmlns:r="${RELATIONSHIPS_NS}" saveData="0" refreshOnLoad="1" createdVersion="6" refreshedVersion="8" minRefreshableVersion="3" recordCount="0" supportSubquery="1" supportAdvancedDrill="1">` +
      `<cacheSource type="external" connectionId="${connectionId}"/>` +
      `<cacheFields count="${cache_fields_xml.length}">${cache_fields_xml.join("")}</cacheFields>` +
      `<cacheHierarchies count="${list.length}">${list.map((entry, index) => hierarchy_xml(entry, index, fields)).join("")}</cacheHierarchies>` +
      '<kpis count="0"/>' +
      `<dimensions count="${dimension_xml.length}">${dimension_xml.join("")}</dimensions>` +
      `<measureGroups count="${group_xml.length}">${group_xml.join("")}</measureGroups>` +
      `<maps count="${maps.length}">${maps.join("")}</maps>` +
      `<extLst><ext uri="{725AE2AE-9491-48be-B2B4-4EB974FC3084}" xmlns:x14="${X14_NS}"><x14:pivotCacheDefinition supportSubqueryNonVisual="1" supportSubqueryCalcMem="1" supportAddCalcMems="1"/></ext></extLst>` +
      "</pivotCacheDefinition>"
    );
  };
  const table = (cache_id: number, location: string): string =>
    table_xml(pivot, list, { fields, items, cache_id, location, row_labels: rowLabels });
  return { cache, table };
}

/** The items a cache field lists, and of a field with a manual filter, the ones it keeps. */
interface FieldItems {
  readonly labels: readonly string[];
  /** The labels a manual filter keeps, lower-case; Excel marks them selected (`s`). */
  readonly selected?: ReadonlySet<string>;
}

/**
 * The items of one cache field: for the first row field, the labels its
 * current output shows, which Excel lays the table out from; for a field
 * with a manual filter, also the items it keeps, which an OLAP pivot marks
 * selected and shows alone, as Excel writes them.
 */
function field_items(
  pivot: ModelPivot,
  field: CacheField,
  index: number,
  row_labels: readonly string[] | undefined,
): FieldItems | undefined {
  const shows_labels = row_labels !== undefined && index === 0;
  const kept =
    field.source === undefined || field.axis === "axisPage"
      ? undefined
      : pivot.kept.get(field.source);
  if (kept === undefined) return shows_labels ? { labels: row_labels } : undefined;
  const labels = shows_labels ? [...row_labels] : [];
  const listed = new Set(labels.map((label) => label.toLowerCase()));
  for (const value of kept) {
    const text = String(value);
    if (listed.has(text.toLowerCase())) continue;
    listed.add(text.toLowerCase());
    labels.push(text);
  }
  return { labels, selected: new Set(kept.map((value) => String(value).toLowerCase())) };
}

/** The member unique name of one item of a column hierarchy (`[T].[C].&[key]`). */
function member_name(hierarchy: Hierarchy, item: string | number): string {
  return `${hierarchy.uniqueName}.&${bracket(String(item))}`;
}

/** What a model pivot's table part writes besides the pivot and its hierarchies. */
interface TableParts {
  readonly fields: readonly CacheField[];
  /** The items of each cache field, as the cache lists them. */
  readonly items: readonly (FieldItems | undefined)[];
  readonly cache_id: number;
  /** The `<location>` attributes. */
  readonly location: string;
  readonly row_labels: readonly string[] | undefined;
}

function table_xml(
  pivot: ModelPivot,
  list: readonly Hierarchy[],
  { fields, items, cache_id, location, row_labels }: TableParts,
): string {
  const definition = pivot.pivot;
  const pivot_fields = fields.map((field, index) => {
    if (field.axis === undefined) {
      return '<pivotField dataField="1" subtotalTop="0" showAll="0" defaultSubtotal="0"/>';
    }
    const open = `<pivotField axis="${field.axis}" allDrilled="1" subtotalTop="0" showAll="0" dataSourceSort="1" defaultSubtotal="0" defaultAttributeDrillState="1"`;
    const listed = items[index];
    if (listed === undefined) return `${open}/>`;
    const item_xml = listed.labels.map((label, item) => {
      const selected = listed.selected?.has(label.toLowerCase()) ? ' s="1"' : "";
      return `<item${selected} x="${item}"/>`;
    });
    return `${open}><items count="${item_xml.length}">${item_xml.join("")}</items></pivotField>`;
  });
  const index_of = (axis: CacheField["axis"]) =>
    fields.flatMap((field, index) => (field.axis === axis ? [index] : []));
  const rows = index_of("axisRow");
  const columns = index_of("axisCol");
  const pages = index_of("axisPage");
  const values = fields.flatMap((field, index) => (field.axis === undefined ? [index] : []));
  const values_on_rows = definition.valuesOnRows === true;
  const many_values = values.length > 1;
  const row_fields = [...rows, ...(many_values && values_on_rows ? [VALUES_FIELD] : [])];
  const column_fields = [...columns, ...(many_values && !values_on_rows ? [VALUES_FIELD] : [])];
  const fields_xml = (tag: string, list_of: readonly number[]) =>
    list_of.length === 0
      ? ""
      : `<${tag} count="${list_of.length}">${list_of.map((field) => `<field x="${field}"/>`).join("")}</${tag}>`;
  const page_xml = pages.map((field_index) => {
    const field = fields[field_index];
    const hierarchy = field === undefined ? undefined : list[field.hierarchy];
    const shown = field?.source === undefined ? undefined : pivot.pages.get(field.source);
    // Several items show as (All) in the page field; the hierarchy lists them.
    const item = shown?.length === 1 ? shown[0] : undefined;
    const name =
      hierarchy === undefined
        ? ""
        : item === undefined
          ? `${hierarchy.uniqueName}.[All]`
          : member_name(hierarchy, item);
    return `<pageField fld="${field_index}" hier="${field?.hierarchy ?? 0}" name="${attribute(name)}" cap="${attribute(item === undefined ? "All" : String(item))}"/>`;
  });
  // The hierarchy of each report filter that shows several items, with them.
  const multiple = new Map<number, readonly (string | number)[]>();
  for (const field of fields) {
    const shown = field.source === undefined ? undefined : pivot.pages.get(field.source);
    if (field.axis === "axisPage" && shown !== undefined && shown.length > 1) {
      multiple.set(field.hierarchy, shown);
    }
  }
  const data_xml = values.map((field_index, value_index) => {
    const value = pivot.values[value_index];
    const caption = value?.caption;
    const subtotal = value?.implicit ? value.subtotal : "count";
    return `<dataField${caption === undefined ? "" : ` name="${attribute(caption)}"`} fld="${field_index}"${subtotal === undefined ? "" : ` subtotal="${subtotal}"`} baseField="0" baseItem="0"/>`;
  });
  const hierarchies_xml = list.map((entry, index) => {
    const shown = multiple.get(index);
    if (shown !== undefined) {
      const members = shown.map(
        (item) => `<member name="${attribute(member_name(entry, item))}"/>`,
      );
      return `<pivotHierarchy multipleItemSelectionAllowed="1" dragToData="1"><members count="${members.length}" level="1">${members.join("")}</members></pivotHierarchy>`;
    }
    return entry.kind === "column" || entry.kind === "implicit"
      ? '<pivotHierarchy dragToData="1"/>'
      : '<pivotHierarchy dragToRow="0" dragToCol="0" dragToPage="0" dragToData="1"/>';
  });
  const usage = (tag: string, entry: string, list_of: readonly number[]) =>
    list_of.length === 0
      ? ""
      : `<${tag} count="${list_of.length}">${list_of.map((field) => `<${entry} hierarchyUsage="${field === VALUES_FIELD ? VALUES_FIELD : (fields[field]?.hierarchy ?? 0)}"/>`).join("")}</${tag}>`;
  const style = definition.style?.name ?? "PivotStyleLight16";
  return (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
    `<pivotTableDefinition xmlns="${MAIN_NS}" name="${attribute(definition.name)}" cacheId="${cache_id}" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="8" minRefreshableVersion="3" useAutoFormatting="1" itemPrintTitles="1" createdVersion="6" indent="0"${definition.rowTotals === false ? ' rowGrandTotals="0"' : ""}${definition.columnTotals === false ? ' colGrandTotals="0"' : ""}${values_on_rows && many_values ? ' dataOnRows="1"' : ""} outline="1" outlineData="1" multipleFieldFilters="0">` +
    `<location ${location}${pages.length > 0 ? ` rowPageCount="${pages.length}" colPageCount="1"` : ""}/>` +
    `<pivotFields count="${pivot_fields.length}">${pivot_fields.join("")}</pivotFields>` +
    fields_xml("rowFields", row_fields) +
    (row_labels === undefined ? "" : row_items_xml(row_labels, definition.rowTotals !== false)) +
    fields_xml("colFields", column_fields) +
    (row_labels === undefined ? "" : column_items_xml(values.length)) +
    (page_xml.length > 0
      ? `<pageFields count="${page_xml.length}">${page_xml.join("")}</pageFields>`
      : "") +
    (data_xml.length > 0
      ? `<dataFields count="${data_xml.length}">${data_xml.join("")}</dataFields>`
      : "") +
    `<pivotHierarchies count="${hierarchies_xml.length}">${hierarchies_xml.join("")}</pivotHierarchies>` +
    `<pivotTableStyleInfo name="${attribute(style)}" showRowHeaders="${definition.style?.rowHeaders === false ? 0 : 1}" showColHeaders="${definition.style?.columnHeaders === false ? 0 : 1}" showRowStripes="${definition.style?.bandedRows ? 1 : 0}" showColStripes="${definition.style?.bandedColumns ? 1 : 0}" showLastColumn="1"/>` +
    usage("rowHierarchiesUsage", "rowHierarchyUsage", row_fields) +
    usage("colHierarchiesUsage", "colHierarchyUsage", column_fields) +
    `<extLst><ext uri="{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}" xmlns:x14="${X14_NS}"><x14:pivotTableDefinition calculatedMembersInFilters="1" hideValuesRow="1" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"/></ext><ext uri="{E67621CE-5B39-4880-91FE-76760E9C1902}" xmlns:x15="${X15_NS}"><x15:pivotTableUISettings/></ext></extLst>` +
    "</pivotTableDefinition>"
  );
}

/**
 * The rows of a table with one row field, each item in turn and then the
 * grand total; `<x v>` indexes the field's items (ECMA-376 Part 1, `rowItems`).
 */
function row_items_xml(labels: readonly string[], grand_total: boolean): string {
  const items = labels.map((_, item) => (item === 0 ? "<i><x/></i>" : `<i><x v="${item}"/></i>`));
  if (grand_total) items.push('<i t="grand"><x/></i>');
  return `<rowItems count="${items.length}">${items.join("")}</rowItems>`;
}

/** The columns of a table with no column field: one per value, `i` naming its data field. */
function column_items_xml(value_count: number): string {
  const items =
    value_count > 1
      ? Array.from({ length: value_count }, (_, value) =>
          value === 0 ? "<i><x/></i>" : `<i i="${value}"><x v="${value}"/></i>`,
        )
      : ["<i/>"];
  return `<colItems count="${items.length}">${items.join("")}</colItems>`;
}
