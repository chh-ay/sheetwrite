import type {
  DataModel,
  SheetSnapshot,
  StoredTable,
  TableRelationship,
  WorkbookTable,
} from "@sheetwrite/core";
import { type SlopModelTable, workbookTableNameKey } from "@sheetwrite/core/codec";

import { boundedErrorText, emitWarning, type XlsxCodecContext } from "./resources.js";
import {
  decodeXstring,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
} from "./xml.js";

/*
 * Excel's data model ([MS-XLSX] 2.1.6, 2.4.62, 2.6.128-2.6.132):
 * - `workbook.xml` holds `x15:dataModel` in the extension
 *   {FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}: model tables (id, name,
 *   connection) and the active relationships, which name model tables and
 *   columns.
 * - A model table loaded from a worksheet table has a connection in
 *   `connections.xml` whose `x15:rangePr sourceName` is the worksheet table.
 * - The model itself is an [MS-XLDM] binary, `xl/model/item.data`, which the
 *   engine reads. What it can't use is reported.
 */

export const DATA_MODEL_EXTENSION = "{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}";

/** The `x15:dataModel` element of a workbook root, if it has one. */
export function dataModelElement(workbook_root: XmlElement): XmlElement | undefined {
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
  return dataModelElement(workbookRoot) !== undefined;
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

/** The tables of Excel's data model, and the worksheet tables that hold them. */
export interface ExcelModelTables {
  /** The worksheet table of each model table that has one, by model table name. */
  readonly worksheet: ReadonlyMap<string, WorkbookTable>;
  /**
   * The model tables that no worksheet table loads: a query or another source does, or the
   * worksheet table is deleted. The model may fill a worksheet table from one of them.
   */
  readonly loaded: readonly string[];
  /** Of `loaded`, the tables no worksheet table holds: only Excel's model has their rows. */
  readonly modelOnly: readonly string[];
  /** Excel's ID of each table of `modelOnly`, by model table name. */
  readonly modelOnlyIds: ReadonlyMap<string, string>;
  /** The IDs of the connections to the model itself, which its OLAP pivot caches read. */
  readonly modelConnections: ReadonlySet<string>;
}

/**
 * The connections to the model itself, as Excel writes `ThisWorkbookDataModel`:
 * an x15 model connection whose command is the whole model (command type 1).
 */
function model_connections(connections: XmlElement | undefined): Set<string> {
  const ids = new Set<string>();
  for (const connection of connections === undefined
    ? []
    : xmlChildren(connections, "connection")) {
    const id = xmlAttribute(connection, "id");
    const database = xmlChild(connection, "dbPr");
    const whole_model =
      database !== undefined &&
      xmlAttribute(database, "commandType") === "1" &&
      [...xmlDescendants(connection, "connection")].some(
        (extension) => xmlAttribute(extension, "model") === "1",
      );
    if (id !== undefined && whole_model) ids.add(id);
  }
  return ids;
}

/**
 * The tables of the data model in `workbookRoot`, or undefined without one. A
 * model table names its worksheet table of `sheets` through its connection
 * (`connections`), or fills it through a connection to the model (`filled`,
 * by model table name); without a connection, the model table name is the
 * worksheet table name.
 */
export function readExcelModelTables(
  workbookRoot: XmlElement,
  connections: XmlElement | undefined,
  sheets: readonly SheetSnapshot[],
  filled?: ReadonlyMap<string, string>,
): ExcelModelTables | undefined {
  const model = dataModelElement(workbookRoot);
  if (model === undefined) return undefined;
  const sources = connection_sources(connections, workbookRoot);
  const worksheet_tables = new Map<string, WorkbookTable>();
  for (const sheet of sheets) {
    for (const table of sheet.tables ?? []) {
      worksheet_tables.set(workbookTableNameKey(table.name), table);
    }
  }
  const worksheet = new Map<string, WorkbookTable>();
  const loaded: string[] = [];
  const model_only: string[] = [];
  const model_only_ids = new Map<string, string>();
  for (const element of xmlChildren(xmlChild(model, "modelTables") ?? model, "modelTable")) {
    const encoded = xmlAttribute(element, "name");
    if (encoded === undefined) continue;
    const name = decodeXstring(encoded);
    const connection = xmlAttribute(element, "connection");
    const range = connection === undefined ? name : sources.get(decodeXstring(connection));
    const source = filled?.get(name) ?? range;
    const table =
      source === undefined ? undefined : worksheet_tables.get(workbookTableNameKey(source));
    if (table !== undefined) worksheet.set(name, table);
    if (range !== undefined && table !== undefined) continue;
    loaded.push(name);
    if (table !== undefined) continue;
    model_only.push(name);
    const id = xmlAttribute(element, "id");
    model_only_ids.set(name, id === undefined || id === "" ? name : decodeXstring(id));
  }
  return {
    worksheet,
    loaded,
    modelOnly: model_only,
    modelOnlyIds: model_only_ids,
    modelConnections: model_connections(connections),
  };
}

/**
 * `saved` without what it says of a worksheet table that is deleted, if only Excel's model can
 * still have it: that names the same objects, under the ID of the table there (`stored`). Measures
 * stay, because they are found by name alone.
 */
export function withoutDeletedTables(
  saved: DataModel | undefined,
  saved_sheets: readonly SheetSnapshot[],
  sheets: readonly SheetSnapshot[],
  stored: readonly StoredTable[],
): DataModel | undefined {
  if (saved === undefined) return undefined;

  const tables_of = (owners: readonly SheetSnapshot[]) =>
    owners.flatMap(({ tables }) => tables ?? []);
  const in_model = new Set(stored.map(({ name }) => workbookTableNameKey(name)));
  const still_there = new Set([
    ...[...tables_of(sheets), ...stored, ...(saved.storedTables ?? [])].map(({ id }) => id),
    // A table that another program deleted or renamed: `withoutLostRelationships` names its losses.
    ...tables_of(saved_sheets).flatMap(({ id, name }) =>
      in_model.has(workbookTableNameKey(name)) ? [] : [id],
    ),
  ]);
  const is_there = ({ table }: { readonly table: string }) => still_there.has(table);
  const { calculatedColumns: columns, dateTables: dates, hierarchies } = saved;
  return {
    ...saved,
    relationships: saved.relationships.filter(({ from, to }) => is_there(from) && is_there(to)),
    ...(columns ? { calculatedColumns: columns.filter(is_there) } : {}),
    ...(dates ? { dateTables: dates.filter(is_there) } : {}),
    ...(hierarchies ? { hierarchies: hierarchies.filter(is_there) } : {}),
  };
}

/**
 * `model` without the relationships over a worksheet table's column that `saved` had and `sheets`
 * don't have any more, with a warning that names them. Excel's own model brings back one that it
 * renamed itself; without that part, nothing in the file says what became of the column.
 */
export function withoutLostRelationships(
  model: DataModel | undefined,
  saved: readonly SheetSnapshot[],
  sheets: readonly SheetSnapshot[],
  context: XlsxCodecContext,
): DataModel | undefined {
  if (model === undefined || model.relationships.length === 0) return model;

  const key = ({ table, column }: TableRelationship["from"]) => JSON.stringify([table, column]);
  const columns_of = (owners: readonly SheetSnapshot[]) =>
    new Map(
      owners
        .flatMap(({ tables }) => tables ?? [])
        .flatMap((table) =>
          table.columns.map(
            (column) =>
              [
                key({ table: table.id, column: column.id }),
                `${table.name}[${column.name}]`,
              ] as const,
          ),
        ),
    );
  const before = columns_of(saved);
  const now = columns_of(sheets);
  const is_lost = (side: TableRelationship["from"]) => before.has(key(side)) && !now.has(key(side));
  const lost = model.relationships.filter(({ from, to }) => is_lost(from) || is_lost(to));
  if (lost.length === 0) return model;

  const names = lost.map(({ from, to }) =>
    [from, to].map((side) => before.get(key(side)) ?? side.column).join(" to "),
  );
  emitWarning(context, {
    code: "invalid-metadata",
    message: boundedErrorText(
      `Left out relationships of the data model, because their columns are renamed or gone: ${names.join("; ")}`,
    ),
    lost: boundedErrorText(`Relationships: ${names.join("; ")}`),
  });
  return { ...model, relationships: model.relationships.filter((one) => !lost.includes(one)) };
}

/** `tables` as Excel's model names them, with `stored`, which only that model holds. */
export function slopModelTables(
  /** By Excel's names. */
  worksheet: ReadonlyMap<string, WorkbookTable>,
  stored: readonly StoredTable[],
): SlopModelTable[] {
  const on_sheets = [...worksheet].map(([excelName, table]) => ({ ...table, excelName }));
  return [...on_sheets, ...stored.map((table) => ({ ...table, excelName: table.name }))];
}

/** Undefined for a model that has nothing in it. */
export function slopFilledModel(model: DataModel | undefined): DataModel | undefined {
  return model && Object.values(model).some((list) => list.length > 0) ? model : undefined;
}

/** A relationship of Excel's model, by model table and column names. */
interface ExcelRelationshipNames {
  readonly fromTable: string;
  readonly fromColumn: string;
  readonly toTable: string;
  readonly toColumn: string;
}

/** The relationships `x15:modelRelationships` lists, the active ones, by Excel's names. */
export function listedRelationships(listed: XmlElement | undefined): ExcelRelationshipNames[] {
  return (listed === undefined ? [] : xmlChildren(listed, "modelRelationship")).map((element) => {
    const name = (key: string) => decodeXstring(xmlAttribute(element, key) ?? "");
    return {
      fromTable: name("fromTable"),
      fromColumn: name("fromColumn"),
      toTable: name("toTable"),
      toColumn: name("toColumn"),
    };
  });
}
