/**
 * The rules Excel enforces on table parts when it opens a package: a table that breaks one is
 * removed in repair ("Removed Feature: Table from /xl/tables/tableN.xml part"). Each problem
 * names the part and the rule. Not a schema check: the rules Excel is known to repair.
 */

import { type CellRect, parseCellRect } from "../src/cell-reference.js";
import { createCodecContext } from "../src/resources.js";
import {
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
  xmlLocalName,
} from "../src/xml.js";

const CONTEXT = createCodecContext("import");
const DECODER = new TextDecoder();
const UTF16_DECODER = new TextDecoder("utf-16le");
/** CT_Table's children, in schema order. */
const TABLE_CHILD_ORDER = ["autoFilter", "sortState", "tableColumns", "tableStyleInfo", "extLst"];
/** Excel's built-in table styles: Light 1–21, Medium 1–28, Dark 1–11. */
const BUILT_IN_TABLE_STYLE =
  /^TableStyle(?:Light(?:[1-9]|1\d|2[01])|Medium(?:[1-9]|1\d|2[0-8])|Dark(?:[1-9]|1[01]))$/u;
/** A name Excel accepts for a table: letters, digits, `_`, `.` and `\`, not starting with a digit. */
const TABLE_NAME = /^[\p{L}_\\][\p{L}\p{N}_.\\]*$/u;
/** Names Excel refuses because they read as a cell reference. */
const CELL_LIKE_NAME = /^(?:[A-Z]{1,3}\d+|R\d*C\d*|R|C)$/iu;
const MAX_TABLE_NAME_LENGTH = 255;
/** The DataMashup stream's sections up to the metadata: package, permissions, metadata. */
const MASHUP_SECTIONS = 3;
const LETTERS = 26;
const CODE_A = 65;

export type Files = Readonly<Record<string, Uint8Array>>;

export function partXml(files: Files, name: string): XmlElement | undefined {
  const bytes = files[name];
  return bytes ? parseXml(bytes, name, CONTEXT) : undefined;
}

function rels_name(part: string): string {
  const slash = part.lastIndexOf("/");
  return `${part.slice(0, slash + 1)}_rels/${part.slice(slash + 1)}.rels`;
}

/** The part a relationship target names, from the part that holds the relationship. */
function resolve_target(part: string, target: string): string {
  if (target.startsWith("/")) return target.slice(1);
  const segments = part.split("/").slice(0, -1);
  for (const segment of target.split("/")) {
    if (segment === "..") segments.pop();
    else if (segment !== ".") segments.push(segment);
  }
  return segments.join("/");
}

interface Relationship {
  readonly type: string;
  readonly target: string;
  readonly external: boolean;
}

/** The relationships of `part`, by id, with internal targets resolved to part names. */
export function partRelationships(files: Files, part: string): Map<string, Relationship> {
  const root = partXml(files, rels_name(part));
  const result = new Map<string, Relationship>();
  for (const relationship of root ? xmlChildren(root, "Relationship") : []) {
    const external = xmlAttribute(relationship, "TargetMode") === "External";
    const target = xmlAttribute(relationship, "Target") ?? "";
    result.set(xmlAttribute(relationship, "Id") ?? "", {
      type: xmlAttribute(relationship, "Type") ?? "",
      target: external ? target : resolve_target(part, target),
      external,
    });
  }
  return result;
}

function shared_strings(files: Files): string[] {
  const root = partXml(files, "xl/sharedStrings.xml");
  if (!root) return [];
  return xmlChildren(root, "si").map((item) =>
    [...xmlDescendants(item, "t")].map((text) => text.text).join(""),
  );
}

interface CellTexts {
  /** The text Excel shows in each constant cell, by A1 reference. */
  readonly texts: Map<string, string>;
  /** The cells that hold a formula. */
  readonly formulas: Set<string>;
}

function cell_texts(root: XmlElement, strings: readonly string[]): CellTexts {
  const texts = new Map<string, string>();
  const formulas = new Set<string>();
  const sheet_data = xmlChild(root, "sheetData");
  for (const row of sheet_data ? xmlChildren(sheet_data, "row") : []) {
    for (const cell of xmlChildren(row, "c")) {
      const reference = xmlAttribute(cell, "r") ?? "";
      if (xmlChild(cell, "f")) formulas.add(reference);
      const type = xmlAttribute(cell, "t");
      const value = xmlChild(cell, "v")?.text ?? "";
      if (type === "s") {
        texts.set(reference, strings[Number(value)] ?? "");
      } else if (type === "inlineStr") {
        const inline = xmlChild(cell, "is");
        const runs = inline ? [...xmlDescendants(inline, "t")] : [];
        texts.set(reference, runs.map((run) => run.text).join(""));
      } else {
        texts.set(reference, value);
      }
    }
  }
  return { texts, formulas };
}

function a1(row: number, col: number): string {
  let name = "";
  for (let rest = col + 1; rest > 0; rest = Math.floor((rest - 1) / LETTERS)) {
    name = String.fromCharCode(CODE_A + ((rest - 1) % LETTERS)) + name;
  }
  return `${name}${row + 1}`;
}

/** `$A$1` for a cell. */
function absolute_a1(row: number, col: number): string {
  return a1(row, col).replace(/^([A-Z]+)(\d+)$/u, "$$$1$$$2");
}

function overlaps(left: CellRect, right: CellRect): boolean {
  return left.r0 <= right.r1 && left.r1 >= right.r0 && left.c0 <= right.c1 && left.c1 >= right.c0;
}

interface SheetInfo {
  readonly name: string;
  readonly index: number;
  readonly part: string;
}

export function workbookSheets(files: Files, workbook: XmlElement): SheetInfo[] {
  const rels = partRelationships(files, "xl/workbook.xml");
  const sheets = xmlChild(workbook, "sheets");
  return (sheets ? xmlChildren(sheets, "sheet") : []).map((sheet, index) => ({
    name: xmlAttribute(sheet, "name") ?? "",
    index,
    part: rels.get(xmlAttribute(sheet, "id") ?? "")?.target ?? "",
  }));
}

/** The DataMashup metadata items, by item path, as `Type` → `Value` maps. */
function mashup_items(files: Files): Map<string, Map<string, string>> {
  const items = new Map<string, Map<string, string>>();
  for (const [name, bytes] of Object.entries(files)) {
    if (!/^customXml\/item\d+\.xml$/u.test(name)) continue;
    const utf16 = bytes[0] === 0xff && bytes[1] === 0xfe;
    const text = utf16 ? UTF16_DECODER.decode(bytes) : DECODER.decode(bytes);
    const encoded = /<DataMashup[^>]*>([^<]+)<\/DataMashup>/u.exec(text)?.[1];
    if (encoded === undefined) continue;
    const binary = Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0));
    const view = new DataView(binary.buffer);
    let at = 4;
    let metadata = new Uint8Array();
    for (let index = 0; index < MASHUP_SECTIONS; index++) {
      const length = view.getUint32(at, true);
      metadata = binary.subarray(at + 4, at + 4 + length);
      at += 4 + length;
    }
    const xml_length = new DataView(metadata.buffer, metadata.byteOffset).getUint32(4, true);
    const root = parseXml(metadata.subarray(8, 8 + xml_length), name, CONTEXT);
    for (const item of xmlDescendants(root, "Item")) {
      const location = xmlChild(item, "ItemLocation");
      const path = (location && xmlChild(location, "ItemPath")?.text) ?? "";
      const entries = new Map<string, string>();
      for (const entry of xmlDescendants(item, "Entry")) {
        entries.set(xmlAttribute(entry, "Type") ?? "", xmlAttribute(entry, "Value") ?? "");
      }
      items.set(path, entries);
    }
  }
  return items;
}

interface TableContext {
  readonly files: Files;
  readonly sheet: SheetInfo;
  readonly sheetRoot: XmlElement;
  readonly strings: readonly string[];
  readonly definedNames: readonly XmlElement[];
  readonly connections: ReadonlyMap<string, XmlElement>;
  readonly mashup: ReadonlyMap<string, Map<string, string>>;
  readonly styleNames: ReadonlySet<string>;
}

function name_issues(root: XmlElement): string[] {
  const issues: string[] = [];
  for (const value of [xmlAttribute(root, "name") ?? "", xmlAttribute(root, "displayName") ?? ""]) {
    if (
      !TABLE_NAME.test(value) ||
      CELL_LIKE_NAME.test(value) ||
      value.length > MAX_TABLE_NAME_LENGTH
    ) {
      issues.push(`name "${value}" is not a valid table name`);
    }
  }
  return issues;
}

function column_issues(
  root: XmlElement,
  area: CellRect,
  columns: readonly XmlElement[],
  context: TableContext,
): string[] {
  const issues: string[] = [];
  const width = area.c1 - area.c0 + 1;
  const declared = xmlAttribute(xmlChild(root, "tableColumns") ?? root, "count");
  if (columns.length !== width || Number(declared) !== width) {
    issues.push(`has ${columns.length} columns (count ${declared}) for a ${width}-column ref`);
  }
  const names = columns.map((column) => xmlAttribute(column, "name") ?? "");
  const ids = columns.map((column) => xmlAttribute(column, "id") ?? "");
  if (new Set(ids).size !== ids.length) issues.push("column ids repeat");
  if (new Set(names.map((name) => name.toUpperCase())).size !== names.length) {
    issues.push("column names repeat");
  }
  if (names.includes("")) issues.push("a column has no name");
  if ((xmlAttribute(root, "headerRowCount") ?? "1") === "0") return issues;

  const { texts, formulas } = cell_texts(context.sheetRoot, context.strings);
  names.forEach((name, index) => {
    const reference = a1(area.r0, area.c0 + index);
    const header = texts.get(reference) ?? "";
    if (formulas.has(reference)) issues.push(`header ${reference} holds a formula`);
    if (header !== name)
      issues.push(`column "${name}" does not match header ${reference} "${header}"`);
  });
  return issues;
}

/** The rules of one table part. */
function table_issues(part: string, root: XmlElement, context: TableContext): string[] {
  const area = parseCellRect(xmlAttribute(root, "ref") ?? "");
  if (!area) return [`${part}: ref is not a cell range`];
  const issues = name_issues(root);
  const order = root.children.map((child) => TABLE_CHILD_ORDER.indexOf(xmlLocalName(child.name)));
  const out_of_order = order.some(
    (position, index) => position < 0 || (index > 0 && position < (order[index - 1] ?? 0)),
  );
  if (out_of_order) {
    const names = root.children.map((child) => child.name).join(", ");
    issues.push(`children are not in CT_Table order: ${names}`);
  }

  const collection = xmlChild(root, "tableColumns");
  const columns = collection ? xmlChildren(collection, "tableColumn") : [];
  issues.push(...column_issues(root, area, columns, context));

  const auto_filter = xmlChild(root, "autoFilter");
  if (auto_filter) {
    const filtered = parseCellRect(xmlAttribute(auto_filter, "ref") ?? "");
    const totals = (xmlAttribute(root, "totalsRowCount") ?? "0") !== "0";
    const expected = { ...area, r1: area.r1 - (totals ? 1 : 0) };
    if (!filtered || JSON.stringify(filtered) !== JSON.stringify(expected)) {
      const ref = xmlAttribute(auto_filter, "ref");
      issues.push(`autoFilter ref ${ref} is not the header and data of the table`);
    }
    for (const filter of xmlChildren(auto_filter, "filterColumn")) {
      if (Number(xmlAttribute(filter, "colId")) >= columns.length) {
        issues.push("a filterColumn colId is outside the table");
      }
    }
  }

  const style = xmlChild(root, "tableStyleInfo");
  const style_name = style && xmlAttribute(style, "name");
  if (style_name && !BUILT_IN_TABLE_STYLE.test(style_name) && !context.styleNames.has(style_name)) {
    issues.push(`tableStyleInfo names unknown style ${style_name}`);
  }

  const merges = xmlChild(context.sheetRoot, "mergeCells");
  for (const merge of merges ? xmlChildren(merges, "mergeCell") : []) {
    const merged = parseCellRect(xmlAttribute(merge, "ref") ?? "");
    if (merged && overlaps(merged, area)) {
      issues.push(`merged cells ${xmlAttribute(merge, "ref")} overlap the table`);
    }
  }

  if (xmlAttribute(root, "tableType") === "queryTable") {
    issues.push(...query_table_issues(part, root, area, columns, context));
  }
  return issues.map((issue) => `${part}: ${issue}`);
}

/** What the DataMashup metadata of `location` must say for its query to fill the table. */
function fill_issues(
  location: string,
  root: XmlElement,
  columns: readonly XmlElement[],
  context: TableContext,
): string[] {
  const entries = context.mashup.get(`Section1/${location}`);
  if (!entries) return [`no DataMashup metadata for query ${location}`];
  const issues: string[] = [];
  const table = xmlAttribute(root, "displayName");
  const names = JSON.stringify(columns.map((column) => xmlAttribute(column, "name")));
  if (entries.get("FillObjectType") !== "sTable") {
    issues.push(`query ${location} metadata has no FillObjectType Table`);
  }
  if (entries.get("FillTarget") !== `s${table}`) {
    issues.push(`query ${location} metadata does not fill ${table}`);
  }
  if (entries.get("FillColumnNames") !== `s${names}`) {
    issues.push(`query ${location} metadata columns do not match the table`);
  }
  return issues;
}

/**
 * A query table also needs its queryTable part, a field for each column, its connection,
 * the hidden defined name of its range and, for Power Query, its query's fill metadata.
 */
function query_table_issues(
  part: string,
  root: XmlElement,
  area: CellRect,
  columns: readonly XmlElement[],
  context: TableContext,
): string[] {
  const query_target = [...partRelationships(context.files, part).values()].find((relationship) =>
    relationship.type.endsWith("/queryTable"),
  )?.target;
  const query = query_target === undefined ? undefined : partXml(context.files, query_target);
  if (!query) return ["query table has no queryTable part"];

  const issues: string[] = [];
  const fields = [...xmlDescendants(query, "queryTableField")];
  for (const column of columns) {
    const name = xmlAttribute(column, "name");
    const field_id = xmlAttribute(column, "queryTableFieldId");
    const field = fields.find((candidate) => xmlAttribute(candidate, "id") === field_id);
    if (xmlAttribute(column, "uniqueName") === undefined)
      issues.push(`column ${name} has no uniqueName`);
    if (!field || xmlAttribute(field, "tableColumnId") !== xmlAttribute(column, "id")) {
      issues.push(`column ${name} is not filled by queryTableField ${field_id}`);
    }
  }
  if (!xmlChild(root, "autoFilter") && (xmlAttribute(root, "headerRowCount") ?? "1") !== "0") {
    issues.push("query table has no autoFilter");
  }
  const connection_id = xmlAttribute(query, "connectionId") ?? "";
  const connection = context.connections.get(connection_id);
  if (!connection) issues.push(`queryTable connection ${connection_id} is missing`);

  const query_name = xmlAttribute(query, "name") ?? "";
  const sheet_id = String(context.sheet.index);
  const range_name = context.definedNames.find(
    (defined) =>
      xmlAttribute(defined, "name") === query_name &&
      xmlAttribute(defined, "localSheetId") === sheet_id,
  );
  const cells = `${absolute_a1(area.r0, area.c0)}:${absolute_a1(area.r1, area.c1)}`;
  const quoted = `'${context.sheet.name.replaceAll("'", "''")}'!${cells}`;
  // Excel leaves a plain sheet name unquoted; both forms name the same range.
  const accepted = [quoted, `${context.sheet.name}!${cells}`];
  if (!range_name || xmlAttribute(range_name, "hidden") !== "1") {
    issues.push(`no hidden defined name ${query_name} on sheet ${sheet_id}`);
  } else if (!accepted.includes(range_name.text)) {
    issues.push(`defined name ${query_name} is ${range_name.text}, not ${quoted}`);
  }

  const database = connection && xmlChild(connection, "dbPr");
  const source = (database && xmlAttribute(database, "connection")) ?? "";
  const location = /Location=([^;]+);/u.exec(source)?.[1];
  if (location !== undefined) issues.push(...fill_issues(location, root, columns, context));
  return issues;
}

interface TableArea {
  readonly part: string;
  readonly area: CellRect;
}

/** Ids and names of the tables seen so far, for the rules across tables. */
interface TableRegistry {
  readonly ids: Map<string, string>;
  readonly names: Map<string, string>;
  readonly definedNames: ReadonlySet<string>;
}

/** The rules across tables: a unique id and name, no clash with a defined name, no overlap. */
function registry_issues(
  part: string,
  root: XmlElement,
  registry: TableRegistry,
  areas: TableArea[],
): string[] {
  const issues: string[] = [];
  const id = xmlAttribute(root, "id") ?? "";
  const name = (xmlAttribute(root, "displayName") ?? "").toUpperCase();
  const other_id = registry.ids.get(id);
  if (other_id) issues.push(`${part}: id ${id} is also ${other_id}'s`);
  const other_name = registry.names.get(name);
  if (other_name) issues.push(`${part}: name ${name} is also ${other_name}'s`);
  if (registry.definedNames.has(name)) issues.push(`${part}: name ${name} is also a defined name`);
  registry.ids.set(id, part);
  registry.names.set(name, part);
  const area = parseCellRect(xmlAttribute(root, "ref") ?? "");
  if (!area) return issues;
  for (const other of areas) {
    if (overlaps(area, other.area)) issues.push(`${part}: overlaps ${other.part}`);
  }
  areas.push({ part, area });
  return issues;
}

/**
 * The problems Excel would repair in the table parts of unzipped package `files`: every table
 * against the rules above, its query table if it has one, and the workbook's defined names,
 * which table and query table names share.
 */
export function tablePartProblems(files: Files): string[] {
  const issues: string[] = [];
  const workbook = partXml(files, "xl/workbook.xml");
  if (!workbook) return issues;
  const defined = xmlChild(workbook, "definedNames");
  const defined_names = defined ? xmlChildren(defined, "definedName") : [];
  const scoped_names = new Set<string>();
  for (const name of defined_names) {
    const key = `${xmlAttribute(name, "localSheetId") ?? ""}!${(xmlAttribute(name, "name") ?? "").toUpperCase()}`;
    if (scoped_names.has(key)) issues.push(`xl/workbook.xml: defined name ${key} repeats`);
    scoped_names.add(key);
  }
  const connections_root = partXml(files, "xl/connections.xml");
  const connections = new Map(
    (connections_root ? xmlChildren(connections_root, "connection") : []).map((connection) => [
      xmlAttribute(connection, "id") ?? "",
      connection,
    ]),
  );
  const styles = partXml(files, "xl/styles.xml");
  const table_styles = styles ? [...xmlDescendants(styles, "tableStyle")] : [];
  const registry: TableRegistry = {
    ids: new Map(),
    names: new Map(),
    definedNames: new Set(
      defined_names.map((name) => (xmlAttribute(name, "name") ?? "").toUpperCase()),
    ),
  };
  const shared = {
    files,
    strings: shared_strings(files),
    definedNames: defined_names,
    connections,
    mashup: mashup_items(files),
    styleNames: new Set(table_styles.map((style) => xmlAttribute(style, "name") ?? "")),
  };

  for (const sheet of workbookSheets(files, workbook)) {
    const sheet_root = partXml(files, sheet.part);
    if (!sheet_root) continue;
    const sheet_rels = partRelationships(files, sheet.part);
    const areas: TableArea[] = [];
    const parts = xmlChild(sheet_root, "tableParts");
    for (const table_part of parts ? xmlChildren(parts, "tablePart") : []) {
      const relationship = sheet_rels.get(xmlAttribute(table_part, "id") ?? "");
      const root = relationship?.type.endsWith("/table")
        ? partXml(files, relationship.target)
        : undefined;
      if (!relationship || !root) {
        issues.push(`${sheet.part}: tablePart ${xmlAttribute(table_part, "id")} has no table part`);
        continue;
      }
      issues.push(...registry_issues(relationship.target, root, registry, areas));
      issues.push(
        ...table_issues(relationship.target, root, { ...shared, sheet, sheetRoot: sheet_root }),
      );
    }
  }
  return issues;
}
