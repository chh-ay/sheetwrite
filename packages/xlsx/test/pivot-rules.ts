/**
 * The rules Excel enforces on PivotTable parts when it opens a package (ECMA-376 Part 1, 18.10):
 * a pivot that breaks one is removed in repair ("Removed Feature: PivotTable report from
 * /xl/pivotTables/pivotTableN.xml part (PivotTable view)"), and a cache it cannot build stops
 * the open with "The PivotTable report was saved without the underlying data". Each problem names
 * the part and the rule. Not a schema check: the rules Excel is known to enforce.
 */

import { type XmlElement, xmlAttribute, xmlChild, xmlChildren, xmlLocalName } from "../src/xml.js";
import { type Files, partRelationships, partXml, workbookSheets } from "./table-rules.js";

/** The field index OOXML uses for the values pseudo-field on an axis. */
const VALUES_FIELD = -2;
/** `ST_GroupBy` without `groupBy`: a number grouping. */
const NUMBER_GROUPING = "range";

interface CacheFacts {
  readonly fields: readonly XmlElement[];
  /** The items each field's pivot items index: its own grouping's, else its shared items. */
  readonly itemCounts: readonly number[];
}

/** A `count` attribute that disagrees with the children it counts. */
function count_issue(element: XmlElement | undefined, children: number, what: string) {
  const count = element && xmlAttribute(element, "count");
  return count !== undefined && Number(count) !== children
    ? [`${what} count is ${count} but it holds ${children}`]
    : [];
}

function is_field_index(value: string | undefined, fields: number): boolean {
  const index = Number(value);
  return Number.isInteger(index) && index >= 0 && index < fields;
}

/** The problems of a pivot cache's records part: one value per database field, each item it names. */
function record_issues(
  records: XmlElement,
  fields: readonly XmlElement[],
  definition: XmlElement,
): string[] {
  const rows = xmlChildren(records, "r");
  const issues = count_issue(records, rows.length, "records");
  const record_count = xmlAttribute(definition, "recordCount");
  if (record_count !== undefined && Number(record_count) !== rows.length) {
    issues.push(`recordCount is ${record_count} but the records part holds ${rows.length}`);
  }
  const database = fields.filter((field) => xmlAttribute(field, "databaseField") !== "0");
  const item_counts = database.map((field) => xmlChild(field, "sharedItems")?.children.length ?? 0);
  for (const [row, record] of rows.entries()) {
    if (record.children.length !== database.length) {
      issues.push(
        `record ${row} holds ${record.children.length} values for ${database.length} fields`,
      );
      continue;
    }
    for (const [field, value] of record.children.entries()) {
      const is_index = xmlLocalName(value.name) === "x";
      if (is_index && !is_field_index(xmlAttribute(value, "v"), item_counts[field] ?? 0)) {
        issues.push(`record ${row} names an item field ${field} does not list`);
      }
    }
  }
  return issues;
}

/** The problems of one cache field's grouping. */
function group_issues(
  fields: readonly XmlElement[],
  index: number,
  has_records: boolean,
): string[] {
  const field = fields[index];
  const group = field && xmlChild(field, "fieldGroup");
  if (!group) return [];
  const issues: string[] = [];
  const parent = xmlAttribute(group, "par");
  if (parent !== undefined && !is_field_index(parent, fields.length)) {
    issues.push(`field ${index} groups into field ${parent}, which the cache does not hold`);
  }
  const base_attribute = xmlAttribute(group, "base");
  const range = xmlChild(group, "rangePr");
  const discrete = xmlChild(group, "discretePr");
  if (!range && !discrete) return issues;
  if (base_attribute !== undefined && !is_field_index(base_attribute, fields.length)) {
    return [
      ...issues,
      `field ${index} groups field ${base_attribute}, which the cache does not hold`,
    ];
  }
  const base = Number(base_attribute ?? index);
  const base_field = fields[base];
  const base_items = base_field && xmlChild(base_field, "sharedItems");
  const group_items = xmlChild(group, "groupItems");
  const group_count = group_items?.children.length ?? 0;
  issues.push(...count_issue(group_items, group_count, `field ${index} groupItems`));
  if (base_field && xmlAttribute(base_field, "databaseField") === "0") {
    issues.push(`field ${index} groups field ${base}, which is not a source field`);
  }
  // With no records, Excel places each record in a group from the base field's items.
  if (!has_records && (base_items?.children.length ?? 0) === 0) {
    issues.push(
      `field ${index} groups field ${base}, which lists no items, and the cache has no records`,
    );
  }
  if (discrete) {
    const members = xmlChildren(discrete, "x");
    issues.push(...count_issue(discrete, members.length, `field ${index} discretePr`));
    if (members.length !== (base_items?.children.length ?? 0)) {
      issues.push(
        `field ${index} places ${members.length} items of field ${base}, which lists another number`,
      );
    }
    if (members.some((member) => !is_field_index(xmlAttribute(member, "v"), group_count))) {
      issues.push(`field ${index} places an item in a group its groupItems do not list`);
    }
  }
  // Excel repairs a date grouping of a field's own items when they are numbers, not dates.
  const group_by = range ? (xmlAttribute(range, "groupBy") ?? NUMBER_GROUPING) : NUMBER_GROUPING;
  const numbers =
    base_items !== undefined &&
    (xmlAttribute(base_items, "containsNumber") === "1" || xmlChildren(base_items, "n").length > 0);
  if (group_by !== NUMBER_GROUPING && base === index && numbers) {
    issues.push(`field ${index} groups its own numbers by ${group_by}; Excel groups dates`);
  }
  return issues;
}

/** The problems of a pivot cache definition and its records, and the item counts its tables index. */
function cache_issues(
  files: Files,
  part: string,
  definition: XmlElement,
): {
  issues: string[];
  facts: CacheFacts;
} {
  const cache_fields = xmlChild(definition, "cacheFields");
  const fields = cache_fields ? xmlChildren(cache_fields, "cacheField") : [];
  const issues = count_issue(cache_fields, fields.length, "cacheFields");
  const records_id = xmlAttribute(definition, "id");
  const records_relationship =
    records_id === undefined ? undefined : partRelationships(files, part).get(records_id);
  const records =
    records_relationship?.type.endsWith("/pivotCacheRecords") === true
      ? partXml(files, records_relationship.target)
      : undefined;
  if (records_id !== undefined && !records)
    issues.push(`r:id ${records_id} names no pivotCacheRecords part`);
  // saveData defaults to true: the cache says its records part exists.
  if (!records && xmlAttribute(definition, "saveData") !== "0") {
    issues.push("saves its data (saveData) but has no records part");
  }
  if (records) issues.push(...record_issues(records, fields, definition));
  for (const [index, field] of fields.entries()) {
    const shared = xmlChild(field, "sharedItems");
    issues.push(...count_issue(shared, shared?.children.length ?? 0, `field ${index} sharedItems`));
    issues.push(...group_issues(fields, index, records !== undefined));
  }
  const item_counts = fields.map((field) => {
    const group = xmlChild(field, "fieldGroup");
    const own_items = group && xmlChild(group, "groupItems");
    return (own_items ?? xmlChild(field, "sharedItems"))?.children.length ?? 0;
  });
  return {
    issues: issues.map((issue) => `${part}: ${issue}`),
    facts: { fields, itemCounts: item_counts },
  };
}

/** The problems of a pivot table against the cache it names. */
function table_issues(part: string, table: XmlElement, facts: CacheFacts): string[] {
  const field_count = facts.fields.length;
  const pivot_fields = xmlChild(table, "pivotFields");
  const fields = pivot_fields ? xmlChildren(pivot_fields, "pivotField") : [];
  const issues = count_issue(pivot_fields, fields.length, "pivotFields");
  if (fields.length !== field_count) {
    issues.push(`has ${fields.length} pivot fields for ${field_count} cache fields`);
  }
  for (const [index, field] of fields.entries()) {
    const items = xmlChild(field, "items");
    const listed = items ? xmlChildren(items, "item") : [];
    issues.push(...count_issue(items, listed.length, `pivot field ${index} items`));
    const item_count = facts.itemCounts[index] ?? 0;
    if (
      listed.some((item) => {
        const position = xmlAttribute(item, "x");
        return position !== undefined && !is_field_index(position, item_count);
      })
    ) {
      issues.push(`pivot field ${index} names an item its cache field does not list`);
    }
  }
  for (const axis of ["rowFields", "colFields"]) {
    const list = xmlChild(table, axis);
    const entries = list ? xmlChildren(list, "field") : [];
    issues.push(...count_issue(list, entries.length, axis));
    for (const entry of entries) {
      const index = xmlAttribute(entry, "x");
      if (Number(index) !== VALUES_FIELD && !is_field_index(index, field_count)) {
        issues.push(`${axis} names field ${index}, which the cache does not hold`);
      }
    }
  }
  for (const [list_name, entry_name] of [
    ["pageFields", "pageField"],
    ["dataFields", "dataField"],
  ] as const) {
    const list = xmlChild(table, list_name);
    const entries = list ? xmlChildren(list, entry_name) : [];
    issues.push(...count_issue(list, entries.length, list_name));
    for (const entry of entries) {
      if (!is_field_index(xmlAttribute(entry, "fld"), field_count)) {
        issues.push(
          `${list_name} names field ${xmlAttribute(entry, "fld")}, which the cache does not hold`,
        );
      }
    }
  }
  return issues.map((issue) => `${part}: ${issue}`);
}

/** The column number of `letters`, A = 1. */
function column_number(letters: string): number {
  return [...letters].reduce((total, letter) => total * 26 + letter.charCodeAt(0) - 64, 0);
}

/** The letters of column `number`, 1 = A. */
function column_letters(number: number): string {
  let letters = "";
  for (let rest = number; rest > 0; rest = Math.floor((rest - 1) / 26)) {
    letters = String.fromCharCode(65 + ((rest - 1) % 26)) + letters;
  }
  return letters;
}

/** The references of the cells a worksheet part writes. */
function written_cells(files: Files, part: string): Set<string> {
  const xml = new TextDecoder().decode(files[part] ?? new Uint8Array());
  return new Set([...xml.matchAll(/<c r="([A-Z]+\d+)"/gu)].map((match) => match[1] ?? ""));
}

/**
 * The problems of a table's `<location>` on a sheet that writes `cells`.
 * Excel lays a refreshed pivot out over its whole report body, so a one-cell
 * location (left for the reading application to lay out) must have no
 * written output beside it, which Excel shows as #SPILL!. A larger location
 * holds its first data row and column, the header row at or above the data.
 */
function location_issues(table: XmlElement, cells: ReadonlySet<string>): string[] {
  const location = xmlChild(table, "location");
  const match = /^([A-Z]+)(\d+)(?::([A-Z]+)(\d+))?$/u.exec(
    location ? (xmlAttribute(location, "ref") ?? "") : "",
  );
  if (!location || !match) return ["has no location range"];
  const [, first_col = "", first_row = "", last_col, last_row] = match;
  if (last_col === undefined || last_row === undefined) {
    const right = `${column_letters(column_number(first_col) + 1)}${first_row}`;
    const below = `${first_col}${Number(first_row) + 1}`;
    return cells.has(right) || cells.has(below)
      ? ["its location is one cell, but the sheet writes its output beside it"]
      : [];
  }
  const rows = Number(last_row) - Number(first_row) + 1;
  const cols = column_number(last_col) - column_number(first_col) + 1;
  const header_row = Number(xmlAttribute(location, "firstHeaderRow"));
  const data_row = Number(xmlAttribute(location, "firstDataRow"));
  const data_col = Number(xmlAttribute(location, "firstDataCol"));
  const issues: string[] = [];
  if (!(data_row < rows && data_col < cols)) {
    issues.push("its first data cell is outside its location");
  }
  if (!(header_row <= data_row)) issues.push("its first header row is below its first data row");
  return issues;
}

/**
 * The problems of the PivotTables, by name, that the workbook's slicer and
 * timeline caches connect: each must be updated in a version after Excel
 * 2007 (3), or Excel treats it as a pivot in compatibility mode and drops its
 * slicers and timelines without a repair.
 */
function slicer_version_issues(files: Files, tables: ReadonlyMap<string, XmlElement>): string[] {
  const issues: string[] = [];
  for (const relationship of partRelationships(files, "xl/workbook.xml").values()) {
    if (!/\/(?:slicerCache|timelineCache)$/u.test(relationship.type)) continue;
    const cache = partXml(files, relationship.target);
    const connected = cache && xmlChild(cache, "pivotTables");
    for (const entry of connected ? xmlChildren(connected, "pivotTable") : []) {
      const name = xmlAttribute(entry, "name") ?? "";
      const table = tables.get(name);
      const version = Number((table && xmlAttribute(table, "updatedVersion")) ?? 0);
      if (table && version <= 3) {
        issues.push(
          `${relationship.target}: PivotTable ${name} was last updated in version ${version}, so Excel drops the slicer`,
        );
      }
    }
  }
  return issues;
}

/**
 * The PivotTable problems of a package: each workbook pivot cache resolves to a cache
 * definition, each worksheet pivot table to the cache its `cacheId` names, and each cache and
 * table holds what the other indexes. Each table's location covers its written output, and
 * each table a slicer or timeline connects is updated after Excel 2007.
 */
export function pivotPartProblems(files: Files): string[] {
  const workbook = partXml(files, "xl/workbook.xml");
  if (!workbook) return [];
  const issues: string[] = [];
  const workbook_rels = partRelationships(files, "xl/workbook.xml");
  const caches = new Map<string, { part: string; facts: CacheFacts }>();
  const pivot_caches = xmlChild(workbook, "pivotCaches");
  for (const cache of pivot_caches ? xmlChildren(pivot_caches, "pivotCache") : []) {
    const cache_id = xmlAttribute(cache, "cacheId") ?? "";
    const relationship = workbook_rels.get(xmlAttribute(cache, "id") ?? "");
    const definition =
      relationship?.type.endsWith("/pivotCacheDefinition") === true
        ? partXml(files, relationship.target)
        : undefined;
    if (!relationship || !definition) {
      issues.push(`xl/workbook.xml: pivotCache ${cache_id} has no pivotCacheDefinition part`);
      continue;
    }
    if (caches.has(cache_id)) issues.push(`xl/workbook.xml: pivotCache ${cache_id} repeats`);
    const checked = cache_issues(files, relationship.target, definition);
    issues.push(...checked.issues);
    caches.set(cache_id, { part: relationship.target, facts: checked.facts });
  }
  const tables = new Map<string, XmlElement>();
  for (const sheet of workbookSheets(files, workbook)) {
    let cells: Set<string> | undefined;
    for (const relationship of partRelationships(files, sheet.part).values()) {
      if (!relationship.type.endsWith("/pivotTable")) continue;
      const part = relationship.target;
      const table = partXml(files, part);
      if (!table) continue;
      tables.set(xmlAttribute(table, "name") ?? "", table);
      cells ??= written_cells(files, sheet.part);
      issues.push(...location_issues(table, cells).map((issue) => `${part}: ${issue}`));
      const cache_id = xmlAttribute(table, "cacheId") ?? "";
      const cache = caches.get(cache_id);
      const cache_parts = [...partRelationships(files, part).values()]
        .filter((entry) => entry.type.endsWith("/pivotCacheDefinition"))
        .map((entry) => entry.target);
      if (!cache) {
        issues.push(`${part}: cacheId ${cache_id} names no workbook pivotCache`);
        continue;
      }
      if (cache_parts.length !== 1 || cache_parts[0] !== cache.part) {
        issues.push(
          `${part}: its pivotCacheDefinition relationship is not cacheId ${cache_id}'s ${cache.part}`,
        );
      }
      issues.push(...table_issues(part, table, cache.facts));
    }
  }
  return [...issues, ...slicer_version_issues(files, tables)];
}
