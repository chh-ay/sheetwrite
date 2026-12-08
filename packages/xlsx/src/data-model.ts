import type {
  DataModel,
  SheetSnapshot,
  TableColumnRef,
  TableRelationship,
  WorkbookTable,
} from "@sheetwrite/core";
import { workbookTableNameKey } from "@sheetwrite/core/codec";

import { emitWarning, type XlsxCodecContext } from "./resources.js";
import { decodeXstring, type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "./xml.js";

/*
 * Excel's data model ([MS-XLSX] 2.1.6, 2.4.62, 2.6.128-2.6.132):
 * - `workbook.xml` holds `x15:dataModel` in the extension
 *   {FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}: model tables (id, name,
 *   connection) and the active relationships, which name model tables and
 *   columns.
 * - A model table loaded from a worksheet table has a connection in
 *   `connections.xml` whose `x15:rangePr sourceName` is the worksheet table.
 * - The model itself is an [MS-XLDM] binary that Sheetwrite does not read.
 * Only relationships between two worksheet tables become Sheetwrite
 * relationships; others are reported.
 */

const DATA_MODEL_EXTENSION = "{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}";

/** The `x15:dataModel` element of a workbook root, if it has one. */
function data_model_element(workbook_root: XmlElement): XmlElement | undefined {
  const extensions = xmlChild(workbook_root, "extLst");
  if (extensions === undefined) return undefined;
  for (const extension of xmlChildren(extensions, "ext")) {
    if (xmlAttribute(extension, "uri")?.toUpperCase() !== DATA_MODEL_EXTENSION) continue;
    const model = xmlChild(extension, "dataModel");
    if (model !== undefined) return model;
  }
  return undefined;
}

export function hasExcelDataModel(workbookRoot: XmlElement): boolean {
  return data_model_element(workbookRoot) !== undefined;
}

/**
 * The worksheet table that each defined name refers to as a whole, as
 * Excel's hidden `_xlcn.` names do (`Orders[]`), by lower-case name.
 */
function defined_table_names(workbook_root: XmlElement): Map<string, string> {
  const tables = new Map<string, string>();
  for (const definition of xmlChildren(
    xmlChild(workbook_root, "definedNames") ?? workbook_root,
    "definedName",
  )) {
    const name = xmlAttribute(definition, "name");
    const table = /^([^[\]!']+)\[(?:#All)?\]$/i.exec(decodeXstring(definition.text).trim())?.[1];
    if (name !== undefined && table !== undefined) {
      tables.set(decodeXstring(name).toLowerCase(), table);
    }
  }
  return tables;
}

/**
 * Worksheet table name of each connection that loads a range into the model,
 * by connection name. The range is a table name, or a defined name that
 * refers to the table.
 */
function connection_sources(
  connections: XmlElement | undefined,
  workbook_root: XmlElement,
): Map<string, string> {
  const sources = new Map<string, string>();
  const named_tables = defined_table_names(workbook_root);
  for (const connection of connections === undefined
    ? []
    : xmlChildren(connections, "connection")) {
    const name = xmlAttribute(connection, "name");
    const extensions = xmlChild(connection, "extLst");
    if (name === undefined || extensions === undefined) continue;
    for (const extension of xmlChildren(extensions, "ext")) {
      const range = xmlChild(xmlChild(extension, "connection") ?? extension, "rangePr");
      const source = range === undefined ? undefined : xmlAttribute(range, "sourceName");
      if (source === undefined) continue;
      const decoded = decodeXstring(source);
      sources.set(decodeXstring(name), named_tables.get(decoded.toLowerCase()) ?? decoded);
    }
  }
  return sources;
}

/** Whether two tables are joined already, directly or through other relationships. */
function joined(parents: Map<string, string>, left: string, right: string): boolean {
  const root = (table: string): string => {
    let current = table;
    for (let parent = parents.get(current); parent !== undefined; parent = parents.get(current)) {
      current = parent;
    }
    return current;
  };
  const left_root = root(left);
  const right_root = root(right);
  if (left_root === right_root) return true;
  parents.set(left_root, right_root);
  return false;
}

/** A relationship of Excel's data model between two worksheet tables. */
interface ExcelRelationship {
  /** Many side, by stable table and column IDs. */
  from: TableColumnRef;
  /** One side, by stable table and column IDs. */
  to: TableColumnRef;
  /** `Table[Column] → Table[Column]` with Excel's names, for warnings. */
  described: string;
}

/** Key of a relationship by its four stable IDs. */
function relationship_key({ from, to }: Pick<TableRelationship, "from" | "to">): string {
  return JSON.stringify([from.table, from.column, to.table, to.column]);
}

/**
 * The workbook's data model after Excel edited it: `saved`, Sheetwrite's own
 * model from its metadata, with the relationships of Excel's data model
 * between worksheet tables of `sheets` merged in by stable table and column
 * IDs. A saved relationship stays unless both its tables are in Excel's model
 * and Excel no longer lists it, which is how Excel keeps a relationship that
 * was deleted there. Undefined when neither has relationships or measures.
 */
export function readExcelDataModel(
  workbookRoot: XmlElement,
  connections: XmlElement | undefined,
  sheets: readonly SheetSnapshot[],
  saved: DataModel | undefined,
  context: XlsxCodecContext,
): DataModel | undefined {
  const model = data_model_element(workbookRoot);
  const listed = model === undefined ? undefined : xmlChild(model, "modelRelationships");
  if (model === undefined) return saved;

  const sources = connection_sources(connections, workbookRoot);
  const worksheet_tables = new Map<string, WorkbookTable>();
  for (const sheet of sheets) {
    for (const table of sheet.tables ?? []) {
      worksheet_tables.set(workbookTableNameKey(table.name), table);
    }
  }

  // A model table names its worksheet table through its connection; without
  // one, the model table name is the worksheet table name.
  const model_tables = new Map<string, WorkbookTable>();
  for (const element of xmlChildren(xmlChild(model, "modelTables") ?? model, "modelTable")) {
    const name = xmlAttribute(element, "name");
    const connection = xmlAttribute(element, "connection");
    if (name === undefined) continue;
    const source = connection === undefined ? undefined : sources.get(decodeXstring(connection));
    const table = worksheet_tables.get(workbookTableNameKey(source ?? decodeXstring(name)));
    if (table !== undefined) model_tables.set(decodeXstring(name), table);
  }

  const excel = excel_relationships(listed, model_tables, context);
  const listed_keys = new Set(excel.map(relationship_key));
  const in_model = new Set([...model_tables.values()].map((table) => table.id));
  const relationships = (saved?.relationships ?? []).filter(
    (relationship) =>
      listed_keys.has(relationship_key(relationship)) ||
      !in_model.has(relationship.from.table) ||
      !in_model.has(relationship.to.table),
  );
  const parents = new Map<string, string>();
  for (const relationship of relationships) {
    joined(parents, relationship.from.table, relationship.to.table);
  }
  const kept_keys = new Set(relationships.map(relationship_key));
  for (const { from, to, described } of excel) {
    if (kept_keys.has(relationship_key({ from, to }))) continue;
    if (joined(parents, from.table, to.table)) {
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Excel data model relationship ${described} was not imported because it would join two tables a second time`,
      });
      continue;
    }
    relationships.push({ id: unused_relationship_id(relationships), from, to });
  }
  const merged: DataModel = { ...saved, relationships };
  return relationships.length > 0 || (merged.measures?.length ?? 0) > 0 ? merged : undefined;
}

/** `excel-relationship-N` with the lowest N that no relationship has. */
function unused_relationship_id(relationships: readonly TableRelationship[]): string {
  const taken = new Set(relationships.map((relationship) => relationship.id));
  let number = 1;
  while (taken.has(`excel-relationship-${number}`)) number += 1;
  return `excel-relationship-${number}`;
}

/**
 * Excel's model relationships between worksheet tables. Relationships that
 * name a table outside the worksheet, or join a table to itself, are reported.
 */
function excel_relationships(
  listed: XmlElement | undefined,
  model_tables: ReadonlyMap<string, WorkbookTable>,
  context: XlsxCodecContext,
): ExcelRelationship[] {
  const relationships: ExcelRelationship[] = [];
  for (const element of listed === undefined ? [] : xmlChildren(listed, "modelRelationship")) {
    const names = ["fromTable", "fromColumn", "toTable", "toColumn"].map((key) => {
      const value = xmlAttribute(element, key);
      return value === undefined ? undefined : decodeXstring(value);
    });
    const [from_table, from_column, to_table, to_column] = names;
    const from = from_table === undefined ? undefined : model_tables.get(from_table);
    const to = to_table === undefined ? undefined : model_tables.get(to_table);
    const from_id = from?.columns.find((column) => column.name === from_column)?.id;
    const to_id = to?.columns.find((column) => column.name === to_column)?.id;
    const described = `${from_table ?? "?"}[${from_column ?? "?"}] → ${to_table ?? "?"}[${to_column ?? "?"}]`;
    if (from === undefined || to === undefined || from_id === undefined || to_id === undefined) {
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Excel data model relationship ${described} was not imported because a table is not a worksheet table`,
      });
      continue;
    }
    if (from.id === to.id) {
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Excel data model relationship ${described} was not imported because it would join two tables a second time`,
      });
      continue;
    }
    relationships.push({
      from: { table: from.id, column: from_id },
      to: { table: to.id, column: to_id },
      described,
    });
  }
  return relationships;
}
