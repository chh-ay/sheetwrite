/*
 * Writes a workbook's data model as Excel's own ([MS-XLSX] 2.1.6, 2.4.62,
 * 2.6.128–2.6.132; [MS-XLDM]): the `xl/model/item.data` part, a connection
 * per model table and the model connection in `connections.xml`, the hidden
 * `_xlcn.` name of each model table, and the `x15:dataModel` extension of
 * the workbook. Excel on Windows then opens the file with the relationships
 * and measures in its data model.
 *
 * A model table whose worksheet table a saved query fills is loaded by that
 * query, as Excel loads a query "to a table and to the Data Model": the
 * model binds the table to an encrypted data source naming the query's
 * connection, and the worksheet table is filled from the model. This writer
 * then writes `connections.xml` for the queries too.
 *
 * A table only Excel's model held (a stored table) is written back as its
 * query loads it, with the rows Excel stored (stored-table-write.ts); one
 * that cannot be is reported as lost.
 *
 * A model this writer cannot represent is not written at all, and the
 * export says why: the workbook then keeps its model in Sheetwrite metadata,
 * as before, rather than risk a part Excel rejects.
 *
 * This module loads only for workbooks with a data model.
 */

import type {
  CellScalar,
  Style,
  DashboardItemExport,
  DataModel,
  PivotDefinition,
  SheetSnapshot,
  StoredTable,
  TableRelationship,
  WorkbookSnapshot,
  WorkbookTable,
  XlsxSourceDataModel,
  XlsxWorkbookExportContext,
} from "@sheetwrite/core";
import {
  isDamagedModel,
  numberFormatDateKind,
  OpenExcelModel,
  shownNumberFormat,
} from "@sheetwrite/core/codec";

import { elementXml } from "../chart-xml.js";
import { RELATIONSHIPS_NS } from "../format.js";
import { excelModelLost, retainedPartBytes } from "../preservation.js";
import {
  type QueryConnection,
  queryConnectionDescription,
  queryConnectionName,
  queryConnectionXml,
} from "../query-connection.js";
import type { QueryTableBinding } from "../query-table.js";
import { emitWarning, type XlsxCodecContext } from "../resources.js";
import type { WorkbookWriteHook } from "../writer.js";
import { escapeXml, type XmlElement, xmlAttribute } from "../xml.js";
import { DAX_FUNCTIONS } from "./dax-functions.js";
import { DAX_PIECES, daxTable, withDaxTables } from "./dax-pieces.js";
import {
  AGGREGATION_FUNCTIONS,
  heldValues,
  type Model,
  type ModelColumn,
  type ModelColumnType,
  type ModelHierarchy,
  type ModelImplicitMeasure,
  type ModelMeasure,
  type ModelNames,
  type ModelRelationship,
  type ModelTable,
  writeItemData,
} from "./item-data.js";
import { type ExcelSummary, readExcelSummaries } from "./measure-import.js";
import { modelNamesFormula, type PivotFormulaTarget } from "./model-formula.js";
import { IMPLICIT_MEASURES, type ModelPivotPlan, planModelPivots } from "./model-pivot-plan.js";
import { type ModelPivotParts, modelPivotParts } from "./model-pivot.js";
import { type ExcelColumn, readExcelColumns } from "./relationship-import.js";
import {
  keptQueryConnections,
  type RetainedModelConnections,
  retainedModelConnections,
} from "./retained-connections.js";
import type { StoredWrite, StoredWrites } from "./stored-table-write.js";

const MAIN_NS = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const X15_NS = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
/** [MS-XLSX] 2.2.4.4: the `x15:dataModel` extension of `<workbook>`. */
const DATA_MODEL_EXTENSION = "{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}";
/** [MS-XLSX] 2.2.4.8: the `x15:connection` extension of `<connection>`. */
const CONNECTION_EXTENSION = "{DE250136-89BD-433C-8126-D09CA5730AF9}";
const POWER_PIVOT_DATA_REL =
  "http://schemas.openxmlformats.org/officeDocument/2006/relationships/powerPivotData";
const CONNECTIONS_REL = `${RELATIONSHIPS_NS}/connections`;
const CONNECTIONS_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.connections+xml";
/** [MS-XLSX] 2.1.6: the content type of the data model part. */
const MODEL_CONTENT = "application/vnd.openxmlformats-officedocument.model+data";
/** The model connection's name and ID, which model pivot caches name too. */
const MODEL_CONNECTION_NAME = "ThisWorkbookDataModel";
const MODEL_CONNECTION_ID = 1;

/** Why a workbook's model is not written; the export reports it. */
class ModelRefusal {
  constructor(readonly reason: string) {}
}

/**
 * A model the export writes as Excel's own, before the queries that load
 * its tables are known: the Power Query writer runs between the two steps.
 */
export interface DataModelPlan {
  readonly built: BuiltModel;
  readonly retained: RetainedModelConnections | undefined;
  /** The model's worksheet tables that saved queries fill, by stable ID. */
  readonly queryTables: ReadonlySet<string>;
}

/** A worksheet table of the model and where its cells are. */
interface SourceTable {
  readonly table: WorkbookTable;
  readonly sheet: SheetSnapshot;
}

/** Values of each cell of a sheet, by row and column, for the cells a table covers. */
class SheetValues {
  private readonly literals = new Map<string, CellScalar>();
  private readonly styles = new Map<string, Style>();

  constructor(
    private readonly sheet: SheetSnapshot,
    content: XlsxWorkbookExportContext,
  ) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        const key = `${block.startRow + cell.rowOffset}:${block.startCol + cell.colOffset}`;
        if (cell.style) this.styles.set(key, cell.style);
        const value = cell.value;
        if (value.kind === "literal") this.literals.set(key, value.value);
        else if (value.kind === "error") this.literals.set(key, value.error);
      }
    }
    for (const formula of content.formulaValues?.get(sheet.id) ?? []) {
      this.literals.set(`${formula.row}:${formula.col}`, formula.value);
    }
    for (const spill of content.spills?.get(sheet.id) ?? []) {
      for (const [index, value] of spill.values.entries()) {
        const row = spill.row + Math.floor(index / spill.cols);
        const col = spill.col + (index % spill.cols);
        this.literals.set(`${row}:${col}`, value);
      }
    }
  }

  value(row: number, col: number): CellScalar {
    return this.literals.get(`${row}:${col}`) ?? null;
  }

  isDate(row: number, col: number): boolean {
    const column = this.sheet.columns[col];
    const format = shownNumberFormat(this.styles.get(`${row}:${col}`) ?? null, column);
    return numberFormatDateKind(format) === "date";
  }
}

const ERROR_TEXT = /^#(?:NULL!|DIV\/0!|VALUE!|REF!|NAME\?|NUM!|N\/A|SPILL!|CALC!|GETTING_DATA)$/;

/** Excel's type for a worksheet column it loads into the model, from its values. */
function column_type(values: readonly CellScalar[], dated: boolean): ModelColumnType {
  const present = values.filter((value) => value !== null);
  if (present.length > 0 && present.every((value) => typeof value === "boolean")) return "boolean";
  if (present.every((value) => typeof value === "number")) {
    if (dated && present.length > 0) return "date";
    return present.every((value) => Number.isSafeInteger(value)) ? "wholeNumber" : "decimalNumber";
  }
  return "text";
}

function model_column(name: string, raw: readonly CellScalar[], dated: boolean): ModelColumn {
  for (const value of raw) {
    if (typeof value === "string" && ERROR_TEXT.test(value)) {
      throw new ModelRefusal(`column ${name} holds an error value`);
    }
  }
  // Excel loads an empty string as a blank.
  const values = raw.map((value) => (value === "" ? null : value));
  const type = column_type(values, dated);
  return { name, type, values: typed_values(values, type) };
}

/** `values` as a column of `type` holds them: a text column has no number and no boolean. */
function typed_values(values: readonly CellScalar[], type: ModelColumnType): readonly CellScalar[] {
  if (type !== "text") return values;
  return values.map((value) => {
    if (value === null || value === "") return null;
    if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
    return String(value);
  });
}

/** Characters Excel's model file names cannot hold. */
const UNSAFE_CHARACTER = /[\\/:*?"<>|.]/;

/** Whether a name has a character a model file name cannot hold. */
function is_unsafe_name(name: string): boolean {
  if (UNSAFE_CHARACTER.test(name)) return true;
  for (let index = 0; index < name.length; index += 1) {
    if (name.charCodeAt(index) < 0x20) return true;
  }
  return false;
}

function model_table(
  source: SourceTable,
  content: XlsxWorkbookExportContext,
  model: DataModel | undefined,
): ModelTable {
  const { table, sheet } = source;
  if (!table.headerRow) throw new ModelRefusal(`table ${table.name} has no header row`);
  if (is_unsafe_name(table.name))
    throw new ModelRefusal(`table ${table.name} has a name the model cannot store`);
  const first = table.range.start.row + 1;
  const last = table.range.end.row - (table.totalsRow ? 1 : 0);
  if (last < first) throw new ModelRefusal(`table ${table.name} has no data rows`);
  const values = new SheetValues(sheet, content);
  const columns: ModelColumn[] = table.columns.map((column, index) => {
    if (is_unsafe_name(column.name)) {
      throw new ModelRefusal(
        `column ${table.name}[${column.name}] has a name the model cannot store`,
      );
    }
    const col = table.range.start.col + index;
    const raw: CellScalar[] = [];
    let dated = true;
    for (let row = first; row <= last; row += 1) {
      const value = values.value(row, col);
      raw.push(value);
      if (typeof value === "number" && !values.isDate(row, col)) dated = false;
    }
    return { ...model_column(column.name, raw, dated), id: column.id };
  });
  columns.push(...calculated_columns(table.id, table.name, last - first + 1, content, model));
  return { name: table.name, columns };
}

/** The calculated columns of table `id`, each with the values the engine computed for its `rows` rows. */
function calculated_columns(
  id: string,
  name: string,
  rows: number,
  content: XlsxWorkbookExportContext,
  model: DataModel | undefined,
): ModelColumn[] {
  return (model?.calculatedColumns ?? []).flatMap((calculated) => {
    if (calculated.table !== id) return [];
    const described = `calculated column ${name}[${calculated.name}]`;
    if (is_unsafe_name(calculated.name)) {
      throw new ModelRefusal(`${described} has a name the model cannot store`);
    }
    const computed = content.calculatedColumns?.get(calculated.id);
    if (computed?.length !== rows) throw new ModelRefusal(`${described} has no values`);
    return [
      {
        ...model_column(calculated.name, computed, false),
        id: calculated.id,
        expression: calculated.formula.replace(/^=/, ""),
      },
    ];
  });
}

/**
 * A stored table as the model loads it: by its query, with the columns Excel
 * stored, then its calculated columns.
 */
function stored_model_table(
  table: StoredTable,
  written: StoredWrite,
  content: XlsxWorkbookExportContext,
  model: DataModel | undefined,
): ModelTable {
  for (const name of [table.name, ...table.columns.map((column) => column.name)]) {
    if (is_unsafe_name(name)) {
      throw new ModelRefusal(
        `Excel data model table ${table.name} has a name the model cannot store`,
      );
    }
  }
  const { query, connection } = written.binding;
  return {
    name: table.name,
    columns: [
      ...written.columns,
      ...calculated_columns(table.id, table.name, table.rows, content, model),
    ],
    query: { name: query, connection, dataSourceId: derived_guid(`data source ${query}`) },
  };
}

/** 32-bit FNV-1a of `text` from `seed`, for identifiers derived from names. */
function fnv(text: string, seed: number): number {
  let hash = seed >>> 0;
  for (let index = 0; index < text.length; index += 1) {
    hash = Math.imul(hash ^ text.charCodeAt(index), 0x01000193) >>> 0;
  }
  return hash;
}

/** A lower-case GUID derived from `text`, so an export is reproducible. */
function derived_guid(text: string): string {
  const hex = [0x811c9dc5, 0x9e3779b9, 0x7f4a7c15, 0x2545f491]
    .map((seed) => fnv(text, seed).toString(16).padStart(8, "0"))
    .join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
}

/** Keys compare as the model compares them: text without case. */
function key_of(value: string | number | boolean): string {
  return typeof value === "string" ? `s${value.toLowerCase()}` : `${typeof value}${String(value)}`;
}

function check_keys(model: ModelTable, column: number, described: string): void {
  const found = model.columns[column];
  const encoded = found?.encoded;
  if (encoded !== undefined) {
    // A stored column's dictionary holds each value once, so a repeat is a repeated identifier.
    if (encoded.hasBlanks) throw new ModelRefusal(`the key column of ${described} has blanks`);
    const seen = new Uint8Array(encoded.values.length + 3);
    for (const id of encoded.rowIds) {
      if (seen[id] === 1) throw new ModelRefusal(`the key column of ${described} repeats a value`);
      seen[id] = 1;
    }
    return;
  }
  const seen = new Set<string>();
  for (const value of found?.values ?? []) {
    if (value === null) throw new ModelRefusal(`the key column of ${described} has blanks`);
    const key = key_of(value);
    if (seen.has(key)) throw new ModelRefusal(`the key column of ${described} repeats a value`);
    seen.add(key);
  }
}

/** The position of column `id` of a model table, among the columns it has before its calculated ones. */
function column_position(table: ModelTable | undefined, id: string): number {
  return (
    table?.columns.findIndex((column) => column.expression === undefined && column.id === id) ?? -1
  );
}

/**
 * `table` with the date column its date table mark names, checked as Excel's
 * Mark as Date Table checks it: a column of dates, each once, without blanks.
 */
function marked_table(table: ModelTable, id: string, model: DataModel | undefined): ModelTable {
  const mark = model?.dateTables?.find((candidate) => candidate.table === id);
  if (!mark) return table;
  const described = `date table ${table.name}`;
  const column = column_position(table, mark.column);
  if (column < 0) throw new ModelRefusal(`${described} names a removed column`);
  if (table.columns[column]?.type !== "date") {
    throw new ModelRefusal(`the date column of ${described} does not hold dates`);
  }
  check_keys(table, column, described);
  return { ...table, dateColumn: column };
}

/** A relationship by table and column positions, checked as Excel's Create Relationship checks it. */
function model_relationship(
  relationship: TableRelationship,
  positions: ReadonlyMap<string, number>,
  tables: readonly ModelTable[],
): ModelRelationship {
  const end = (side: TableRelationship["from"]) => {
    const table = positions.get(side.table);
    const column = table === undefined ? -1 : column_position(tables[table], side.column);
    if (table === undefined || column < 0)
      throw new ModelRefusal(`relationship ${relationship.id} names a missing table or column`);
    return { table, column };
  };
  const from = end(relationship.from);
  const to = end(relationship.to);
  const from_table = tables[from.table];
  const to_table = tables[to.table];
  const described = `${to_table?.name ?? ""}[${to_table?.columns[to.column]?.name ?? ""}]`;
  if (from_table === undefined || to_table === undefined)
    throw new ModelRefusal(`relationship ${relationship.id} names a missing table`);
  if (from_table.columns[from.column]?.type !== to_table.columns[to.column]?.type) {
    throw new ModelRefusal(`the key columns of the relationship to ${described} differ in type`);
  }
  check_keys(to_table, to.column, `the relationship to ${described}`);
  return {
    id: derived_guid(`relationship ${relationship.id}`),
    fromTable: from.table,
    fromColumn: from.column,
    toTable: to.table,
    toColumn: to.column,
    active: relationship.active !== false,
  };
}

/** What a bare bracketed name, `[Name]`, may name in a DAX formula. */
interface BracketedNames {
  /** The names, lower-case. */
  readonly names: ReadonlySet<string>;
  /** What they are, for a refusal: `a measure`. */
  readonly described: string;
}

/**
 * The DAX text of `formula`, a measure's or a calculated column's that
 * `described` names, or a refusal when it uses something DAX lacks: a
 * function outside the shared set, or a reference that is not a model
 * table column or one of `bracketed`.
 */
function dax_expression(
  described: string,
  formula: string,
  table_names: ReadonlySet<string>,
  bracketed: BracketedNames,
): string {
  const expression = formula.replace(/^=/, "");
  let previous_table = false;
  for (const [piece, quoted_table, name, opener] of expression.matchAll(DAX_PIECES)) {
    if (/^\s$/.test(piece)) continue;
    if (quoted_table !== undefined) {
      const table = quoted_table.replaceAll("''", "'");
      if (!table_names.has(table.toLowerCase())) {
        throw new ModelRefusal(`${described} names ${table}, which is not a model table`);
      }
      previous_table = true;
      continue;
    }
    if (name !== undefined) {
      // A bare name is a whole table, as in COUNTROWS(Sales); followed by `(` it is a function.
      const is_table = opener !== "(" && table_names.has(name.toLowerCase());
      if (opener === "[" && !is_table) {
        throw new ModelRefusal(`${described} names ${name}, which is not a model table`);
      }
      // DAX reads TRUE and FALSE without parentheses as well, and DATEADD's interval is a keyword.
      const is_constant =
        opener === undefined && /^(?:TRUE|FALSE|DAY|MONTH|QUARTER|YEAR)$/i.test(name);
      if (
        !is_table &&
        !is_constant &&
        (opener !== "(" || DAX_FUNCTIONS[name.toUpperCase()] !== true)
      ) {
        throw new ModelRefusal(`${described} uses ${name}, which DAX does not have`);
      }
      previous_table = opener === "[";
      continue;
    }
    if (/^\[./.test(piece)) {
      const bracketed_name = piece.slice(1, -1);
      if (
        !previous_table &&
        !bracketed.names.has(bracketed_name.replaceAll("]]", "]").toLowerCase())
      ) {
        throw new ModelRefusal(
          `${described} names [${bracketed_name}], which is not ${bracketed.described}`,
        );
      }
    } else if (!/^(?:"[\s\S]*"|\d.*|[-+*/^&=<>(),])$/.test(piece)) {
      // A comment, or a sign that DAX lacks.
      throw new ModelRefusal(`${described} has a formula DAX cannot read`);
    }
    previous_table = false;
  }
  // Sheetwrite leaves `Größe` without quotes, and Excel does not.
  return withDaxTables(expression, (table, piece) =>
    piece === table && table_names.has(table.toLowerCase()) ? daxTable(table) : piece,
  );
}

/**
 * The worksheet tables the model needs: related tables, measure tables, model
 * pivot tables, and the tables of the model of the file the workbook came from.
 */
function source_tables(
  snapshot: WorkbookSnapshot,
  retained_tables: ReadonlySet<string>,
): SourceTable[] {
  const by_id = new Map<string, SourceTable>();
  for (const sheet of snapshot.sheets) {
    for (const table of sheet.tables ?? []) by_id.set(table.id, { table, sheet });
  }
  const needed = new Set<string>();
  const model = snapshot.workbook.dataModel;
  for (const relationship of model?.relationships ?? []) {
    needed.add(relationship.from.table);
    needed.add(relationship.to.table);
  }
  for (const measure of model?.measures ?? []) needed.add(measure.table);
  for (const date_table of model?.dateTables ?? []) needed.add(date_table.table);
  for (const column of model?.calculatedColumns ?? []) needed.add(column.table);
  for (const hierarchy of model?.hierarchies ?? []) needed.add(hierarchy.table);
  for (const sheet of snapshot.sheets) {
    for (const pivot of sheet.pivots ?? []) {
      if (!("model" in pivot.source)) continue;
      needed.add(pivot.source.model.table);
      for (const field of pivot.source.model.fields) needed.add(field.table);
    }
  }
  // Tables the file's own model had stay in it, for the pivots kept from that file.
  return [...by_id.values()].filter(
    (source) => needed.has(source.table.id) || retained_tables.has(source.table.name.toLowerCase()),
  );
}

/**
 * A hierarchy as the model stores it: its levels by column position, the
 * ones whose column is gone skipped; none when no level is left. A
 * hierarchy's store lists its levels between `$` signs, so neither its
 * name nor a level's may hold one.
 */
function model_hierarchy(
  hierarchy: { readonly name: string; readonly table: string; readonly levels: readonly string[] },
  positions: ReadonlyMap<string, number>,
  tables: readonly ModelTable[],
): ModelHierarchy[] {
  const table = positions.get(hierarchy.table);
  const model = table === undefined ? undefined : tables[table];
  if (table === undefined || model === undefined) return [];
  const described = `hierarchy ${model.name}[${hierarchy.name}]`;
  if (is_unsafe_name(hierarchy.name) || hierarchy.name.includes("$")) {
    throw new ModelRefusal(`${described} has a name the model cannot store`);
  }
  const levels = hierarchy.levels.flatMap((id) => {
    const index = model.columns.findIndex((column) => column.id === id);
    return index < 0 ? [] : [index];
  });
  for (const level of levels) {
    if (model.columns[level]?.name.includes("$")) {
      throw new ModelRefusal(`${described} has a level whose name the model cannot store`);
    }
  }
  return levels.length === 0 ? [] : [{ name: hierarchy.name, table, levels }];
}

/**
 * The model and how the workbook's tables map onto it: its worksheet tables
 * first, by position (`sources`), then the stored tables it writes back.
 */
interface BuiltModel {
  readonly model: Model;
  readonly sources: readonly SourceTable[];
  /** Each model table's position, by stable table ID. */
  readonly positions: ReadonlyMap<string, number>;
}

/** The model to write, or the reason it cannot be written. */
function build_model(
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  retained_tables: ReadonlySet<string>,
  stored: StoredWrites,
): BuiltModel | ModelRefusal {
  try {
    const sources = source_tables(snapshot, retained_tables);
    const data_model = snapshot.workbook.dataModel;
    const stored_tables = (data_model?.storedTables ?? []).flatMap((table) => {
      const written = stored.get(table.id);
      return written === undefined || typeof written === "string"
        ? []
        : [{ id: table.id, table: stored_model_table(table, written, content, data_model) }];
    });
    if (sources.length + stored_tables.length === 0)
      return new ModelRefusal("it has no model tables");
    const ids = [
      ...sources.map((source) => source.table.id),
      ...stored_tables.map((entry) => entry.id),
    ];
    const tables = [
      ...sources.map((source) => model_table(source, content, data_model)),
      ...stored_tables.map((entry) => entry.table),
    ].map((table, index) => marked_table(table, ids[index] ?? "", data_model));
    const positions = new Map(ids.map((id, index) => [id, index]));
    const relationships = (data_model?.relationships ?? []).map((relationship) =>
      model_relationship(relationship, positions, tables),
    );
    const table_names = new Set(tables.map((table) => table.name.toLowerCase()));
    const column_names = new Set(
      tables.flatMap((table) => table.columns.map((column) => column.name.toLowerCase())),
    );
    const measure_names = new Set(
      (data_model?.measures ?? []).map((measure) => measure.name.toLowerCase()),
    );
    const measures: ModelMeasure[] = (data_model?.measures ?? []).map((measure) => {
      const table = positions.get(measure.table);
      if (table === undefined) throw new ModelRefusal(`measure ${measure.name} has no home table`);
      // Excel's model refuses a measure that a column of the model already names (it opens with
      // "An issue with the Data Model" otherwise).
      if (column_names.has(measure.name.toLowerCase())) {
        throw new ModelRefusal(`measure ${measure.name} has the name of a model column`);
      }
      return {
        name: measure.name,
        table,
        expression: dax_expression(`measure ${measure.name}`, measure.formula, table_names, {
          names: measure_names,
          described: "a measure",
        }),
      };
    });
    // A calculated column's bare `[Name]` is a column of its table or a measure.
    for (const table of tables) {
      const names = new Set([
        ...table.columns.map((column) => column.name.toLowerCase()),
        ...measure_names,
      ]);
      for (const column of table.columns) {
        if (column.expression === undefined) continue;
        dax_expression(
          `calculated column ${table.name}[${column.name}]`,
          column.expression,
          table_names,
          { names, described: "a column of its table or a measure" },
        );
      }
    }
    const hierarchies = (data_model?.hierarchies ?? []).flatMap((hierarchy) =>
      model_hierarchy(hierarchy, positions, tables),
    );
    const model: Model = {
      databaseId: derived_guid(`database ${tables.map((table) => table.name).join("\u0000")}`),
      tables,
      relationships,
      measures,
      ...(hierarchies.length > 0 ? { hierarchies } : {}),
    };
    return { model, sources, positions };
  } catch (error) {
    if (error instanceof ModelRefusal) return error;
    throw error;
  }
}

/** The connection a model table is loaded through: its query's, or its worksheet table's. */
function table_connection_name(table: ModelTable): string {
  return table.query ? queryConnectionName(table.query.name) : `WorksheetConnection_${table.name}`;
}

/**
 * `connections.xml`: the connections in `kept`, which keep their IDs, then
 * the model connection, then each model table's
 * connection, then those of the queries that fill a table the model does
 * not load; and the connection each query's output table binds to. A table
 * a query loads has the query's connection, naming its data source as
 * Excel's does, and a connection to the model, which fills the worksheet
 * table.
 */
function connections_xml(
  model: Model,
  sources: readonly SourceTable[],
  model_connection_id: number,
  sheet_queries: readonly QueryConnection[],
  kept: readonly XmlElement[],
): { xml: string; bindings: Map<string, QueryTableBinding>; keptIds: ReadonlySet<number> } {
  const extension = (content: string) =>
    `<extLst><ext uri="${CONNECTION_EXTENSION}" xmlns:x15="${X15_NS}">${content}</ext></extLst>`;
  const bindings = new Map<string, QueryTableBinding>();
  const connections: string[] = [];
  const kept_ids = new Set(kept.map((entry) => Number(xmlAttribute(entry, "id"))));
  let last_id = model_connection_id;
  const new_id = () => {
    do last_id += 1;
    while (kept_ids.has(last_id));
    return last_id;
  };
  for (const [index, table] of model.tables.entries()) {
    const name = escapeXml(table.name);
    const query = table.query;
    if (!query) {
      connections.push(
        `<connection id="${new_id()}" name="WorksheetConnection_${name}" type="102" refreshedVersion="8" minRefreshableVersion="5">${extension(`<x15:connection id="${name}"><x15:rangePr sourceName="_xlcn.WorksheetConnection_${name}"/></x15:connection>`)}</connection>`,
      );
      continue;
    }
    const query_connection = queryConnectionName(query.name);
    connections.push(
      `<connection id="${new_id()}" name="${escapeXml(query_connection)}" description="${escapeXml(queryConnectionDescription(query.name))}" type="100" refreshedVersion="8" minRefreshableVersion="5">${extension(`<x15:connection id="${query.dataSourceId}"/>`)}</connection>`,
    );
    // A table only the model holds (a stored table) fills no worksheet table.
    const table_id = sources[index]?.table.id;
    if (table_id === undefined) continue;
    const filling_id = new_id();
    bindings.set(table_id, { connectionId: filling_id, sourceDataName: query_connection });
    connections.push(
      `<connection id="${filling_id}" keepAlive="1" name="ModelConnection_${name}" description="Data Model" type="5" refreshedVersion="8" minRefreshableVersion="5" saveData="1"><dbPr connection="Data Model Connection" command="${name}" commandType="3"/>${extension('<x15:connection id="" model="1"/>')}</connection>`,
    );
  }
  for (const query of sheet_queries) {
    const filling_id = new_id();
    bindings.set(query.table, { connectionId: filling_id });
    connections.push(queryConnectionXml(filling_id, query.member));
  }
  return {
    xml:
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><connections xmlns="${MAIN_NS}">` +
      kept.map((connection) => elementXml(connection)).join("") +
      `<connection id="${model_connection_id}" keepAlive="1" name="${MODEL_CONNECTION_NAME}" description="Data Model" type="5" refreshedVersion="8" minRefreshableVersion="5"><dbPr connection="Data Model Connection" command="Model" commandType="1"/><olapPr sendLocale="1" rowDrillCount="1000"/>${extension('<x15:connection id="" model="1"/>')}</connection>` +
      `${connections.join("")}</connections>`,
    bindings,
    keptIds: kept_ids,
  };
}

function extension_xml(model: Model): string {
  const tables = model.tables.map(
    (table) =>
      `<x15:modelTable id="${escapeXml(table.name)}" name="${escapeXml(table.name)}" connection="${escapeXml(table_connection_name(table))}"/>`,
  );
  // Excel lists the active relationships here; an inactive one is only in item.data.
  const active = model.relationships.filter((relationship) => relationship.active);
  const relationships = active.map((relationship) => {
    const from = model.tables[relationship.fromTable];
    const to = model.tables[relationship.toTable];
    return `<x15:modelRelationship fromTable="${escapeXml(from?.name ?? "")}" fromColumn="${escapeXml(from?.columns[relationship.fromColumn]?.name ?? "")}" toTable="${escapeXml(to?.name ?? "")}" toColumn="${escapeXml(to?.columns[relationship.toColumn]?.name ?? "")}"/>`;
  });
  return (
    `<ext uri="${DATA_MODEL_EXTENSION}" xmlns:x15="${X15_NS}"><x15:dataModel><x15:modelTables>${tables.join("")}</x15:modelTables>` +
    (relationships.length > 0
      ? `<x15:modelRelationships>${relationships.join("")}</x15:modelRelationships>`
      : "") +
    "</x15:dataModel></ext>"
  );
}

/** Report a stored table the export does not write back, and so loses. */
function stored_loss(context: XlsxCodecContext, name: string, reason: string): void {
  emitWarning(context, {
    code: "model-loss",
    message: `Excel data model table ${name} was not written because ${reason}`,
    lost: `Data Model table from Excel: ${name}`,
    part: "xl/model/item.data",
  });
}

function excel_model_part(snapshot: WorkbookSnapshot): string | undefined {
  return snapshot.workbook.xlsxSource?.graphs.find((graph) => graph.dataModel)?.target;
}

/** What a save has to know about the data model that the file came with. */
export interface SlopExcelModel {
  readonly isFromSheetwrite: boolean;
  /** By table name. Absent if they can't be read. */
  readonly columns: ReadonlyMap<string, readonly ExcelColumn[]> | undefined;
  readonly summaries: readonly ExcelSummary[];
}

/** Undefined if the file came without a data model, or with one that can't be read. */
// Really wanted: the XLSX writer in Rust, which reads the file's own model itself.
export async function slopReadExcelModel(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): Promise<SlopExcelModel | undefined> {
  const source = snapshot.workbook.xlsxSource;
  const part = excel_model_part(snapshot);
  const bytes = source && part !== undefined ? retainedPartBytes(source, part) : undefined;
  if (bytes === undefined) return undefined;
  try {
    const model = await OpenExcelModel.open(bytes, context.limits.maxEntryUncompressedBytes);
    try {
      return {
        isFromSheetwrite: model.isFromSheetwrite(),
        columns: readExcelColumns(model),
        summaries: readExcelSummaries(model),
      };
    } finally {
      model.dispose();
    }
  } catch (error) {
    if (isDamagedModel(error)) return undefined;
    throw error;
  }
}

/**
 * The model of `snapshot` when it can be written as Excel's own, or
 * undefined with a warning when it cannot. A workbook kept from a file with
 * connections other than the model's keeps its model in metadata. `stored`
 * holds the rows of its stored tables (`readStoredWrites`); each one that
 * is not written is reported as lost.
 */
export function prepareDataModel(
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  context: XlsxCodecContext,
  stored: StoredWrites = new Map(),
  excel?: SlopExcelModel,
): DataModelPlan | undefined {
  const retained = retainedModelConnections(snapshot, context);
  const built =
    retained === "other" || retained?.hasOthers
      ? new ModelRefusal("the workbook has other data connections")
      : build_model(snapshot, content, retained?.tableNames ?? new Set(), stored);
  for (const table of snapshot.workbook.dataModel?.storedTables ?? []) {
    const written = stored.get(table.id) ?? "its rows were not read";
    if (typeof written === "string") stored_loss(context, table.name, written);
    else if (built instanceof ModelRefusal) {
      stored_loss(context, table.name, `the data model was not written (${built.reason})`);
    }
  }
  if (built instanceof ModelRefusal) {
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The data model was not written as an Excel data model because ${built.reason}; Sheetwrite metadata keeps it`,
    });
    return undefined;
  }
  const part = excel_model_part(snapshot);
  if (part !== undefined && !excel?.isFromSheetwrite) {
    excelModelLost(context, part, "the data model was changed");
  }
  const filled = new Set(
    (snapshot.workbook.queries ?? []).flatMap((query) =>
      query.output ? [query.output.table] : [],
    ),
  );
  return {
    built,
    retained: retained === "other" ? undefined : retained,
    queryTables: new Set(
      built.sources.flatMap((source) => (filled.has(source.table.id) ? [source.table.id] : [])),
    ),
  };
}

/**
 * The items of the one row field of `pivot` as its current output `shown`
 * lists them, or undefined when the pivot has another layout or the output
 * does not list them as distinct text.
 */
function row_labels(
  pivot: PivotDefinition,
  shown: DashboardItemExport | undefined,
): string[] | undefined {
  if (pivot.rows.length !== 1 || pivot.columns.length > 0 || pivot.valuesOnRows === true) {
    return undefined;
  }
  if (shown?.headerRows === undefined || shown.labelCols !== 1) return undefined;
  const end = shown.cells.length - (pivot.columnTotals === false ? 0 : 1);
  const labels = shown.cells.slice(shown.headerRows, end).map((line) => line[0]);
  const texts = labels.filter(
    (label): label is string => typeof label === "string" && label !== "",
  );
  return texts.length > 0 && texts.length === labels.length && new Set(texts).size === texts.length
    ? texts
    : undefined;
}

/** The model pivots export writes natively, as GETPIVOTDATA calls name them. */
function formula_targets(
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  model: ModelNames,
  plan: ModelPivotPlan,
): PivotFormulaTarget[] {
  const targets: PivotFormulaTarget[] = [];
  for (const sheet of snapshot.sheets) {
    const outputs = content.pivotOutputs?.find((entry) => entry.sheet === sheet.id)?.items;
    for (const pivot of sheet.pivots ?? []) {
      const planned = plan.pivots.get(pivot.id);
      if (planned === undefined || typeof planned === "string") continue;
      const cells = outputs?.find((item) => item.id === pivot.id)?.cells ?? [[]];
      const { row, col } = pivot.anchor;
      targets.push({
        sheet: sheet.name,
        rows: [row, row + Math.max(1, cells.length) - 1],
        columns: [col, col + Math.max(1, ...cells.map((line) => line.length)) - 1],
        values: planned.values,
        fields: [...pivot.rows, ...pivot.columns].flatMap((index) => {
          const field = planned.fields[index];
          const table = field && model.tables[field.table];
          const column = field && table?.columns[field.column];
          return table && column ? [{ table: table.name, column: column.name }] : [];
        }),
      });
    }
  }
  return targets;
}

/**
 * The pivots over the model `loaded`, which name the model connection `connection_id`, the
 * formulas that name those pivots, and the model with the measures that only the pivots need.
 */
function written_pivots<Loaded extends ModelNames>(
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  loaded: Loaded,
  positions: ReadonlyMap<string, number>,
  connection_id: number,
): Required<Pick<WorkbookWriteHook, "modelPivot" | "modelFormula">> & { readonly model: Loaded } {
  const pivot_plan = planModelPivots(snapshot, loaded, positions);
  const model = { ...loaded, implicitMeasures: pivot_plan.implicitMeasures };
  const outputs = new Map(
    (content.pivotOutputs ?? []).flatMap((entry) => entry.items.map((item) => [item.id, item])),
  );
  const pivots = new Map<string, ModelPivotParts | string>();
  for (const [id, pivot] of pivot_plan.pivots) {
    pivots.set(
      id,
      typeof pivot === "string"
        ? pivot
        : modelPivotParts(model, pivot, connection_id, row_labels(pivot.pivot, outputs.get(id))),
    );
  }
  const targets = formula_targets(snapshot, content, model, pivot_plan);
  return {
    model,
    modelPivot: (pivot) => pivots.get(pivot.id),
    modelFormula: (formula, sheet) => modelNamesFormula(formula, sheet, targets),
  };
}

/** The values of `column` in a worksheet table or a stored one, by which a filter knows that it keeps all. */
function filter_values(
  id: string,
  source: SourceTable | undefined,
  written: StoredWrite | string | undefined,
  content: XlsxWorkbookExportContext,
): readonly CellScalar[] {
  if (written !== undefined && typeof written !== "string") {
    const stored = written.columns.find((candidate) => candidate.id === id);
    if (stored) return heldValues(stored);
  }
  const index = source?.table.columns.findIndex((candidate) => candidate.id === id) ?? -1;
  if (source === undefined || index < 0) return content.calculatedColumns?.get(id) ?? [];
  const { range, totalsRow } = source.table;
  const values = new SheetValues(source.sheet, content);
  // Import lists the cells for a filter at (All), whatever type the column has in the model.
  const listed: CellScalar[] = [];
  for (let row = range.start.row + 1; row <= range.end.row - (totalsRow ? 1 : 0); row += 1) {
    listed.push(values.value(row, range.start.col + index));
  }
  return listed;
}

/**
 * The names and types of Excel's own model, with the IDs by which the workbook's pivots name its
 * tables and columns. No cell counts here: Excel looks at them at the next Refresh All.
 */
function model_of_names(
  kept: XlsxSourceDataModel,
  excel_columns: ReadonlyMap<string, readonly ExcelColumn[]>,
  summaries: readonly ExcelSummary[],
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  stored: StoredWrites,
): { readonly model: ModelNames; readonly positions: ReadonlyMap<string, number> } {
  const data_model = snapshot.workbook.dataModel;
  const sources = new Map(
    snapshot.sheets.flatMap((sheet) =>
      (sheet.tables ?? []).map((table): [string, SourceTable] => [table.id, { table, sheet }]),
    ),
  );
  const filtered = new Set(
    snapshot.sheets.flatMap((sheet) =>
      (sheet.pivots ?? []).flatMap(({ source, filters }) =>
        "model" in source
          ? (filters ?? []).map(
              ({ field }) =>
                `${source.model.fields[field]?.table} ${source.model.fields[field]?.column}`,
            )
          : [],
      ),
    ),
  );
  const positions = new Map<string, number>();
  const names = [...excel_columns.keys()];
  const tables = names.map((name, position): ModelTable => {
    const listed = kept.tables.find((table) => table.name === name);
    const stored_table = data_model?.storedTables?.find(
      (table) => table.source.table === (listed?.id ?? name),
    );
    const id = listed?.worksheetTable ?? stored_table?.id;
    if (id !== undefined) positions.set(id, position);
    const source = sources.get(id ?? "");
    const ids = new Map(
      [
        ...(source?.table.columns ?? stored_table?.columns ?? []),
        ...(data_model?.calculatedColumns ?? []).filter((column) => column.table === id),
      ].map((column) => [column.name.toLowerCase(), column.id]),
    );
    const columns = (excel_columns.get(name) ?? []).map((column): ModelColumn => {
      const column_id = ids.get(column.name.toLowerCase());
      if (id === undefined || column_id === undefined) return { ...column, values: [] };
      const values = filtered.has(`${id} ${column_id}`)
        ? filter_values(column_id, source, stored.get(id), content)
        : [];
      return { ...column, id: column_id, values };
    });
    return { name, columns };
  });
  const measures = (data_model?.measures ?? []).flatMap(
    ({ name, table }): ModelNames["measures"] => {
      const position = positions.get(table);
      return position === undefined ? [] : [{ name, table: position }];
    },
  );
  // The workbook part lists the active relationships only, and no other leads a pivot anywhere.
  const relationships = kept.relationships.flatMap((entry): ModelNames["relationships"] => {
    const [from, to] = [names.indexOf(entry.fromTable), names.indexOf(entry.toTable)];
    if (from < 0 || to < 0) return [];
    return [{ fromTable: from, toTable: to, active: true }];
  });
  const same = (left: string, right: string) => left.toLowerCase() === right.toLowerCase();
  const implicit = summaries.flatMap(({ name, summary, table, column }): ModelImplicitMeasure[] => {
    const at = tables.findIndex((candidate) => same(candidate.name, table));
    const index = tables[at]?.columns.findIndex((candidate) => same(candidate.name, column)) ?? -1;
    const aggregation = Object.values(IMPLICIT_MEASURES).find(
      (kind) => kind && AGGREGATION_FUNCTIONS[kind.aggregation] === summary,
    )?.aggregation;
    return index < 0 || aggregation === undefined
      ? []
      : [{ name, table: at, column: index, aggregation }];
  });
  return { model: { tables, relationships, measures, implicitMeasures: implicit }, positions };
}

/**
 * `preserved`, which keeps Excel's data model `kept`, plus the pivots over it. They name the
 * tables as Excel's model does, because a worksheet table can have another name.
 */
// Really wanted: the XLSX writer in Rust, which writes a pivot over the model from names alone.
export function slopPivotsOverKeptModel(
  preserved: WorkbookWriteHook,
  kept: XlsxSourceDataModel,
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  context: XlsxCodecContext,
  stored: StoredWrites = new Map(),
  excel?: SlopExcelModel,
): WorkbookWriteHook {
  const retained = retainedModelConnections(snapshot, context);
  if (retained === undefined || retained === "other") return preserved;
  if (!excel?.columns) {
    return { ...preserved, modelPivot: () => "the tables in Excel's data model can't be read" };
  }
  const { columns, summaries } = excel;
  const { model: names, positions } = model_of_names(
    kept,
    columns,
    summaries,
    snapshot,
    content,
    stored,
  );
  const { model: _model, ...pivots } = written_pivots(
    snapshot,
    content,
    names,
    positions,
    retained.modelConnectionId,
  );
  return { ...preserved, ...pivots };
}

/**
 * `preserved` plus the parts of the model `plan` describes. The saved
 * queries that `preserved` lists load the model tables they fill; the
 * connections of all of them are written here. A kept query table whose
 * connection is not written becomes a plain table: Excel refuses a workbook
 * with a query table that names a missing connection.
 */
export function withDataModel(
  preserved: WorkbookWriteHook | undefined,
  plan: DataModelPlan,
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  context: XlsxCodecContext,
): WorkbookWriteHook {
  const { built, retained } = plan;
  const queries = new Map((preserved?.queryConnections ?? []).map((entry) => [entry.table, entry]));
  const tables = built.model.tables.map((table, index) => {
    const id = built.sources[index]?.table.id;
    const query = id === undefined ? undefined : queries.get(id);
    if (!query?.inModel) return table;
    return {
      ...table,
      query: {
        name: query.member,
        connection: queryConnectionName(query.member),
        dataSourceId: derived_guid(`data source ${query.member}`),
      },
    };
  });
  const loaded: Model = { ...built.model, tables };
  const connection_id = retained?.modelConnectionId ?? MODEL_CONNECTION_ID;
  const { model, ...pivots } = written_pivots(
    snapshot,
    content,
    loaded,
    built.positions,
    connection_id,
  );
  // Replacing a kept connections part keeps its relationship and content type; a retained one
  // the save drops (its queries changed) needs both again.
  const own = (preserved?.workbookRelationships ?? []).some((relationship) =>
    relationship.type.endsWith("/connections"),
  );
  const kept =
    own && retained ? keptQueryConnections(retained, preserved?.queryConnections ?? []) : [];
  const connections = connections_xml(
    model,
    built.sources,
    connection_id,
    (preserved?.queryConnections ?? []).filter((query) => !query.inModel),
    kept,
  );
  const item_data = writeItemData(model);
  // A name the kept parts' hook writes already, from Excel's model of the same file, is written once.
  const named = (preserved?.definedNames ?? []).join("");
  const defined_names = model.tables.flatMap((table) => {
    const name = `_xlcn.WorksheetConnection_${escapeXml(table.name)}`;
    return table.query || named.includes(`name="${name}"`)
      ? []
      : [`<definedName name="${name}" hidden="1">${escapeXml(table.name)}[]</definedName>`];
  });
  const workbook_xml = preserved?.workbookXml;
  const own_count = preserved?.workbookRelationships?.length ?? 0;
  return {
    ...preserved,
    workbookRelationships: [
      ...(preserved?.workbookRelationships ?? []),
      ...(own ? [] : [{ type: CONNECTIONS_REL, target: "connections.xml" }]),
      { type: POWER_PIVOT_DATA_REL, target: "model/item.data" },
    ],
    contentTypeOverrides: [
      ...(preserved?.contentTypeOverrides ?? []),
      ...(own ? [] : [{ part: "xl/connections.xml", contentType: CONNECTIONS_CONTENT }]),
    ],
    contentTypeDefaults: [
      ...(preserved?.contentTypeDefaults ?? []),
      { extension: "data", contentType: MODEL_CONTENT },
    ],
    definedNames: [...(preserved?.definedNames ?? []), ...defined_names],
    ...pivots,
    workbookExtensions: [...(preserved?.workbookExtensions ?? []), extension_xml(model)],
    queryTable(table) {
      const written = connections.bindings.get(table.id);
      if (written) return written;
      const kept_binding = preserved?.queryTable?.(table);
      if (!kept_binding || connections.keptIds.has(kept_binding.connectionId)) return kept_binding;
      emitWarning(context, {
        code: "query-loss",
        message: `The table ${table.name} is saved with its values, but Excel can't refresh it from its query any more, because the data model was changed and written anew.`,
        lost: `The query of the table ${table.name}`,
      });
      return undefined;
    },
    ...(workbook_xml
      ? { workbookXml: (ids: readonly string[]) => workbook_xml(ids.slice(0, own_count)) }
      : {}),
    *parts() {
      for (const part of preserved?.parts?.() ?? []) {
        if (part.name !== "xl/connections.xml") yield part;
      }
      yield { name: "xl/connections.xml", data: new TextEncoder().encode(connections.xml) };
      yield { name: "xl/model/item.data", data: item_data };
    },
  };
}
