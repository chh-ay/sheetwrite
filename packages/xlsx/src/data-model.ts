import type {
  CalculatedColumn,
  DataModel,
  Measure,
  ModelHierarchy,
  SheetSnapshot,
  StoredTable,
  TableColumnRef,
  TableRelationship,
  WorkbookTable,
} from "@sheetwrite/core";
import { workbookTableNameKey } from "@sheetwrite/core/codec";

import type { ExcelMeasure, measureFormula } from "./model/measure-import.js";
import type {
  ExcelDateTableNames,
  ExcelHierarchyNames,
  ExcelRelationshipNames,
} from "./model/relationship-import.js";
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
 * - The model itself is an [MS-XLDM] binary, `xl/model/item.data`; import
 *   reads the measures of its MDX script (`model/measure-import.ts`) and the
 *   calculated columns of its table definitions (`model/relationship-import.ts`).
 * Only relationships between two worksheet tables become Sheetwrite
 * relationships, and only measures and calculated columns over worksheet
 * tables in DAX that the measure language evaluates become Sheetwrite
 * measures and calculated columns; others are reported.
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
 * What import reads from Excel's model part: the measures, how a measure
 * or calculated column becomes a Sheetwrite formula, and the inactive
 * relationships, date tables and calculated columns, which `workbook.xml`
 * does not list.
 */
export interface ExcelModelPart {
  readonly measures: readonly ExcelMeasure[];
  readonly formula: typeof measureFormula;
  readonly inactiveRelationships: readonly ExcelRelationshipNames[];
  readonly dateTables: readonly ExcelDateTableNames[];
  readonly calculatedColumns: readonly ExcelMeasure[];
  readonly hierarchies: readonly ExcelHierarchyNames[];
}

/** The tables of Excel's data model, and the worksheet tables that hold them. */
export interface ExcelModelTables {
  /** The worksheet table of each model table that has one, by model table name. */
  readonly worksheet: ReadonlyMap<string, WorkbookTable>;
  /**
   * The model tables that a query or another source loads, not a worksheet
   * table, though the model may fill a worksheet table from one of them.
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

/** What the merge reads of a model table: a worksheet table, or a stored table. */
type ModelTableShape = Pick<WorkbookTable, "id" | "name"> & {
  readonly columns: readonly { readonly id: string; readonly name: string }[];
};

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
    if (range !== undefined) continue;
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

/**
 * The workbook's data model after Excel edited it: `saved`, Sheetwrite's own
 * model from its metadata, with the relationships of Excel's data model
 * between the worksheet tables of `tables` merged in by stable table and column
 * IDs. A saved relationship stays unless both its tables are in Excel's model
 * and Excel no longer has it, which is how Excel keeps a relationship that
 * was deleted there; one Excel has takes Excel's active or inactive state.
 * Excel's measures, from `excelPart`, join by name: a saved measure of the
 * same name keeps its ID and takes Excel's formula. Calculated columns join
 * the same way, by table and name. Date table marks and hierarchies follow
 * the rule of relationships, by table; a saved hierarchy of Excel's table
 * and name keeps its ID. `listedStored`, the tables only Excel's model holds,
 * take part in the merge as model tables and become the model's stored
 * tables, with the ID of the saved one of the same name.
 * Undefined when neither has relationships, measures, calculated columns,
 * date tables, hierarchies or stored tables.
 */
export function readExcelDataModel(
  workbookRoot: XmlElement,
  tables: ExcelModelTables | undefined,
  saved: DataModel | undefined,
  context: XlsxCodecContext,
  excelPart?: ExcelModelPart,
  listedStored: readonly StoredTable[] = [],
): DataModel | undefined {
  const model = dataModelElement(workbookRoot);
  if (model === undefined || tables === undefined) return saved;
  const listed = xmlChild(model, "modelRelationships");
  const model_tables = new Map<string, ModelTableShape>(tables.worksheet);
  const saved_ids = new Map(
    (saved?.storedTables ?? []).map((table) => [table.name.toLowerCase(), table.id]),
  );
  const stored = listedStored.map((table) => ({
    ...table,
    id: saved_ids.get(table.name.toLowerCase()) ?? table.id,
  }));
  for (const table of stored) model_tables.set(table.name, table);

  const excel = excel_relationships(listedRelationships(listed), model_tables, context);
  const inactive = excel_relationships(
    excelPart?.inactiveRelationships ?? [],
    model_tables,
    context,
  );
  const listed_keys = new Set(excel.map(relationship_key));
  const inactive_keys = new Set(inactive.map(relationship_key));
  const in_model = new Set([...model_tables.values()].map((table) => table.id));
  const relationships = (saved?.relationships ?? [])
    .filter(
      (relationship) =>
        listed_keys.has(relationship_key(relationship)) ||
        inactive_keys.has(relationship_key(relationship)) ||
        !in_model.has(relationship.from.table) ||
        !in_model.has(relationship.to.table),
    )
    .map((relationship): TableRelationship => {
      const key = relationship_key(relationship);
      if (inactive_keys.has(key)) return { ...relationship, active: false };
      if (!listed_keys.has(key) || relationship.active !== false) return relationship;
      const { active: _inactive, ...active } = relationship;
      return active;
    });
  // Two tables join through one active path; inactive relationships may join them again.
  const parents = new Map<string, string>();
  for (const relationship of relationships) {
    if (relationship.active === false) continue;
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
    relationships.push({ id: unused_id(relationships, "excel-relationship"), from, to });
  }
  for (const { from, to } of inactive) {
    if (kept_keys.has(relationship_key({ from, to }))) continue;
    relationships.push({
      id: unused_id(relationships, "excel-relationship"),
      from,
      to,
      active: false,
    });
  }
  const measures = merged_measures(saved?.measures ?? [], model_tables, excelPart, context);
  const date_tables = merged_date_tables(
    saved?.dateTables ?? [],
    model_tables,
    in_model,
    excelPart,
  );
  const calculated_columns = merged_calculated_columns(
    saved?.calculatedColumns ?? [],
    model_tables,
    measures,
    excelPart,
    context,
  );
  const merged: DataModel = {
    ...saved,
    relationships,
    ...(measures.length > 0 ? { measures } : {}),
  };
  if (date_tables.length > 0) merged.dateTables = date_tables;
  else delete merged.dateTables;
  if (calculated_columns.length > 0) merged.calculatedColumns = calculated_columns;
  else delete merged.calculatedColumns;
  const hierarchies = merged_hierarchies(
    saved?.hierarchies ?? [],
    model_tables,
    in_model,
    calculated_columns,
    excelPart,
    context,
  );
  if (hierarchies.length > 0) merged.hierarchies = hierarchies;
  else delete merged.hierarchies;
  // The stored tables are the ones Excel's model has now.
  if (stored.length > 0) merged.storedTables = stored;
  else delete merged.storedTables;
  const empty =
    relationships.length === 0 &&
    measures.length === 0 &&
    date_tables.length === 0 &&
    calculated_columns.length === 0 &&
    hierarchies.length === 0 &&
    stored.length === 0;
  return empty ? undefined : merged;
}

/**
 * `saved` calculated columns with Excel's merged in by table and name,
 * ignoring case: a saved one of the same table and name keeps its ID and
 * takes Excel's formula. One whose table is not a worksheet table, whose
 * name a column of its worksheet table or a measure has, or whose DAX the
 * measure language cannot evaluate, is reported. Without Excel's model
 * part, the saved ones stay.
 */
function merged_calculated_columns(
  saved: readonly CalculatedColumn[],
  model_tables: ReadonlyMap<string, ModelTableShape>,
  measures: readonly Measure[],
  excel: ExcelModelPart | undefined,
  context: XlsxCodecContext,
): CalculatedColumn[] {
  const columns = saved.map((column) => ({ ...column }));
  if (excel === undefined) return columns;
  const tables = new Map(
    [...model_tables].map(([model_name, table]) => [model_name.toLowerCase(), table]),
  );
  const table_names = new Map([...tables].map(([key, table]) => [key, table.name]));
  const measure_names = new Set(measures.map((measure) => measure.name.toLowerCase()));
  for (const column of excel.calculatedColumns) {
    const table = tables.get(column.table.toLowerCase());
    const read = excel.formula(column, table_names);
    const key = column.name.toLowerCase();
    const reason =
      table === undefined
        ? `its table ${column.table} is not a worksheet table`
        : "reason" in read
          ? read.reason
          : table.columns.some((candidate) => candidate.name.toLowerCase() === key) ||
              measure_names.has(key)
            ? "a column of its worksheet table or a measure has its name"
            : undefined;
    if (table === undefined || "reason" in read || reason !== undefined) {
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Excel data model calculated column ${column.table}[${column.name}] was not imported because ${reason}`,
      });
      continue;
    }
    const existing = columns.find(
      (candidate) => candidate.table === table.id && candidate.name.toLowerCase() === key,
    );
    if (existing !== undefined) {
      existing.formula = read.formula;
      continue;
    }
    columns.push({
      id: unused_id(columns, "excel-column"),
      name: column.name,
      table: table.id,
      formula: read.formula,
    });
  }
  return columns;
}

/**
 * `saved` date table marks with Excel's merged in by table: a saved mark of a
 * table in Excel's model goes, as a mark removed there, unless Excel marks
 * that table, whose mark then names Excel's date column. A mark of a table or
 * column outside the worksheet tables is left out. Without Excel's model
 * part, the saved marks stay.
 */
function merged_date_tables(
  saved: readonly TableColumnRef[],
  model_tables: ReadonlyMap<string, ModelTableShape>,
  in_model: ReadonlySet<string>,
  excel: ExcelModelPart | undefined,
): TableColumnRef[] {
  if (excel === undefined) return saved.map((mark) => ({ ...mark }));
  const marks = saved.filter((mark) => !in_model.has(mark.table)).map((mark) => ({ ...mark }));
  for (const { table: table_name, column: column_name } of excel.dateTables) {
    const table = model_tables.get(table_name);
    const key = workbookTableNameKey(column_name);
    const column = table?.columns.find((candidate) => workbookTableNameKey(candidate.name) === key);
    if (table !== undefined && column !== undefined) {
      marks.push({ table: table.id, column: column.id });
    }
  }
  return marks;
}

/**
 * `saved` hierarchies with Excel's merged in by table: a saved hierarchy of a
 * table in Excel's model goes, as one removed there, unless Excel has one of
 * its table and name (ignoring case), whose ID it keeps. A level names a
 * worksheet or calculated column of its table; a hierarchy with a level that
 * names neither, or whose table is not a worksheet table, is reported.
 * Without Excel's model part, the saved hierarchies stay.
 */
function merged_hierarchies(
  saved: readonly ModelHierarchy[],
  model_tables: ReadonlyMap<string, ModelTableShape>,
  in_model: ReadonlySet<string>,
  calculated_columns: readonly CalculatedColumn[],
  excel: ExcelModelPart | undefined,
  context: XlsxCodecContext,
): ModelHierarchy[] {
  const copy = (hierarchy: ModelHierarchy): ModelHierarchy => ({
    ...hierarchy,
    levels: [...hierarchy.levels],
  });
  if (excel === undefined) return saved.map(copy);
  const kept = saved.filter((hierarchy) => !in_model.has(hierarchy.table)).map(copy);
  const tables = new Map(
    [...model_tables].map(([model_name, table]) => [model_name.toLowerCase(), table]),
  );
  for (const hierarchy of excel.hierarchies) {
    const table = tables.get(hierarchy.table.toLowerCase());
    const columns = [
      ...(table?.columns ?? []),
      ...calculated_columns.filter((column) => column.table === table?.id),
    ];
    const levels = hierarchy.levels.flatMap((name) => {
      const key = name.toLowerCase();
      const column = columns.find((candidate) => candidate.name.toLowerCase() === key);
      return column === undefined ? [] : [column.id];
    });
    if (table === undefined || levels.length !== hierarchy.levels.length) {
      const reason =
        table === undefined
          ? `its table ${hierarchy.table} is not a worksheet table`
          : "a level is not a column of its table";
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Excel data model hierarchy ${hierarchy.table}[${hierarchy.name}] was not imported because ${reason}`,
      });
      continue;
    }
    const key = hierarchy.name.toLowerCase();
    const previous = saved.find(
      (candidate) => candidate.table === table.id && candidate.name.toLowerCase() === key,
    );
    kept.push({
      id: previous?.id ?? unused_id([...saved, ...kept], "excel-hierarchy"),
      name: hierarchy.name,
      table: table.id,
      levels,
    });
  }
  return kept;
}

/** `<prefix>-N` with the lowest N that no entry has as its ID. */
function unused_id(entries: readonly { readonly id: string }[], prefix: string): string {
  const taken = new Set(entries.map((entry) => entry.id));
  let number = 1;
  while (taken.has(`${prefix}-${number}`)) number += 1;
  return `${prefix}-${number}`;
}

/**
 * `saved` with Excel's measures merged in by name, ignoring case. A measure
 * whose home table is not a worksheet table, or whose DAX the measure
 * language cannot evaluate, is reported, and a saved one of its name stays
 * as it was.
 */
function merged_measures(
  saved: readonly Measure[],
  model_tables: ReadonlyMap<string, ModelTableShape>,
  excel: ExcelModelPart | undefined,
  context: XlsxCodecContext,
): Measure[] {
  const measures = saved.map((measure) => ({ ...measure }));
  if (excel === undefined) return measures;
  const tables = new Map(
    [...model_tables].map(([model_name, table]) => [model_name.toLowerCase(), table]),
  );
  const table_names = new Map([...tables].map(([key, table]) => [key, table.name]));
  for (const measure of excel.measures) {
    const home = tables.get(measure.table.toLowerCase());
    const read = excel.formula(measure, table_names);
    if (home === undefined || "reason" in read) {
      const reason =
        home === undefined
          ? `its table ${measure.table} is not a worksheet table`
          : "reason" in read
            ? read.reason
            : "";
      emitWarning(context, {
        code: "unsupported-feature",
        message: `Excel data model measure ${measure.name} was not imported because ${reason}`,
      });
      continue;
    }
    const key = measure.name.toLowerCase();
    const existing = measures.find((candidate) => candidate.name.toLowerCase() === key);
    if (existing !== undefined) {
      existing.formula = read.formula;
      existing.table = home.id;
      continue;
    }
    measures.push({
      id: unused_id(measures, "excel-measure"),
      name: measure.name,
      table: home.id,
      formula: read.formula,
    });
  }
  return measures;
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

/**
 * Excel's model relationships between worksheet tables. Relationships that
 * name a table outside the worksheet, or join a table to itself, are reported.
 */
function excel_relationships(
  names: readonly ExcelRelationshipNames[],
  model_tables: ReadonlyMap<string, ModelTableShape>,
  context: XlsxCodecContext,
): ExcelRelationship[] {
  const relationships: ExcelRelationship[] = [];
  for (const {
    fromTable: from_table,
    fromColumn: from_column,
    toTable: to_table,
    toColumn: to_column,
  } of names) {
    const from = model_tables.get(from_table);
    const to = model_tables.get(to_table);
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
