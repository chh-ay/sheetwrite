/*
 * What a workbook's data model needs beside its part `xl/model/item.data`, which the engine writes
 * ([MS-XLSX] 2.1.6, 2.4.62, 2.6.128–2.6.132): a connection per model table and the model
 * connection in `connections.xml`, the hidden `_xlcn.` name of each model table, the
 * `x15:dataModel` extension of the workbook, and the pivots over the model.
 *
 * A table that a query loads has the query's connection. If a worksheet shows it, the worksheet
 * table is filled from the model, as Excel loads a query "to a table and to the Data Model".
 *
 * This module loads only for workbooks with a data model.
 */

import type {
  DashboardItemExport,
  PivotDefinition,
  WorkbookSnapshot,
  WorkbookTable,
  XlsxSourceDataModel,
  XlsxWorkbookExportContext,
} from "@sheetwrite/core";
import {
  type ExcelModelPlan,
  type ExcelModelQuery,
  type ExcelModelSummary,
  isDamagedModel,
  type NewExcelModel,
  OpenExcelModel,
  type SlopModelTable,
  type XlsxStoreCells,
} from "@sheetwrite/core/codec";

import { elementXml } from "../chart-xml.js";
import { slopModelTables } from "../data-model.js";
import { RELATIONSHIPS_NS } from "../format.js";
import { excelModelLost, retainedPartBytes } from "../preservation.js";
import {
  type QueryConnection,
  queryConnectionDescription,
  queryConnectionName,
  queryConnectionXml,
} from "../query-connection.js";
import { queriesDigest } from "../query-digest.js";
import type { QueryTableBinding } from "../query-table.js";
import { emitWarning, type XlsxCodecContext } from "../resources.js";
import type { WorkbookWriteHook } from "../writer.js";
import { escapeXml, type XmlElement, xmlAttribute } from "../xml.js";
import { type ExcelSummary, readExcelSummaries } from "./measure-import.js";
import { modelNamesFormula, type PivotFormulaTarget } from "./model-formula.js";
import {
  AGGREGATION_FUNCTIONS,
  type ModelColumnType,
  type ModelImplicitMeasure,
  type ModelNameColumn,
  type ModelNames,
} from "./model-names.js";
import { IMPLICIT_MEASURES, type ModelPivotPlan, planModelPivots } from "./model-pivot-plan.js";
import { type ModelPivotParts, modelPivotParts } from "./model-pivot.js";
import { type ExcelColumn, readExcelColumns } from "./relationship-import.js";
import {
  keptConnections,
  type RetainedModelConnections,
  retainedModelConnections,
} from "./retained-connections.js";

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

/** A model that the engine is ready to write, before the queries that load its tables are known. */
export interface DataModelPlan {
  readonly model: NewExcelModel;
  readonly plan: ExcelModelPlan;
  readonly retained: RetainedModelConnections | undefined;
  /** The worksheet tables of the model, by stable ID. */
  readonly worksheet: ReadonlyMap<string, WorkbookTable>;
  /** Those of them that saved queries fill, by stable ID. */
  readonly queryTables: ReadonlySet<string>;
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

/** A table of the new model, with the query that loads it. */
type ModelTable = Pick<ExcelModelPlan["tables"][number], "name"> & {
  readonly query: ExcelModelQuery | undefined;
  readonly worksheet: WorkbookTable | undefined;
  /** What a defined name calls its cells. No two tables share one. */
  readonly range: string;
};

/** As Excel does, a table `Sales.2024` is called `Sales 2024` in the model, and so is a connection. */
function name_in_model(name: string): string {
  return name.replaceAll(/[\\/:*?"<>|.]/gu, " ").trim();
}

/** The name of a table that no sheet has, as a defined name can have it. Adds it to `taken`. */
function free_range_name(name: string, taken: Set<string>): string {
  let range = name.replaceAll(/[^\p{L}\p{N}_.]/gu, "_");
  while (taken.has(range.toLowerCase())) range += "_";
  taken.add(range.toLowerCase());
  return range;
}

function table_connection_name(table: ModelTable): string {
  return table.query ? table.query.connection : `WorksheetConnection_${table.range}`;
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
  tables: readonly ModelTable[],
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
  for (const table of tables) {
    const { query, worksheet } = table;
    const name = escapeXml(table.name);
    if (!query) {
      const connection = escapeXml(table_connection_name(table));
      connections.push(
        `<connection id="${new_id()}" name="${connection}" type="102" refreshedVersion="8" minRefreshableVersion="5">${extension(`<x15:connection id="${name}"><x15:rangePr sourceName="_xlcn.${connection}"/></x15:connection>`)}</connection>`,
      );
      continue;
    }
    connections.push(
      `<connection id="${new_id()}" name="${escapeXml(query.connection)}" description="${escapeXml(queryConnectionDescription(query.name))}" type="100" refreshedVersion="8" minRefreshableVersion="5">${extension(`<x15:connection id="${escapeXml(query.dataSource)}"/>`)}</connection>`,
    );
    if (worksheet === undefined) continue;
    const filling_id = new_id();
    bindings.set(worksheet.id, { connectionId: filling_id, sourceDataName: query.connection });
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

function extension_xml(tables: readonly ModelTable[], plan: ExcelModelPlan): string {
  const listed = tables.map(
    (table) =>
      `<x15:modelTable id="${escapeXml(table.name)}" name="${escapeXml(table.name)}" connection="${escapeXml(table_connection_name(table))}"/>`,
  );
  // Excel lists the active relationships here; an inactive one is only in item.data.
  const active = plan.relationships.filter((relationship) => relationship.active);
  const relationships = active.map(
    ({ fromTable: from, fromColumn: from_column, toTable: to, toColumn: to_column }) =>
      `<x15:modelRelationship fromTable="${escapeXml(from)}" fromColumn="${escapeXml(from_column)}" toTable="${escapeXml(to)}" toColumn="${escapeXml(to_column)}"/>`,
  );
  return (
    `<ext uri="${DATA_MODEL_EXTENSION}" xmlns:x15="${X15_NS}"><x15:dataModel><x15:modelTables>${listed.join("")}</x15:modelTables>` +
    (relationships.length > 0
      ? `<x15:modelRelationships>${relationships.join("")}</x15:modelRelationships>`
      : "") +
    "</x15:dataModel></ext>"
  );
}

function model_loss(context: XlsxCodecContext, lost: string): void {
  emitWarning(context, { code: "model-loss", message: lost, lost, part: "xl/model/item.data" });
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
 * Whether the mashup that defines `query` is written: the retained Power
 * Query part while the saved queries are as imported, or else the saved
 * query of that name, which a Power Query codec writes anew.
 */
function query_written(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  query: string,
): boolean {
  const digest = queriesDigest(snapshot.workbook.queries);
  const graphs = snapshot.workbook.xlsxSource?.graphs ?? [];
  if (graphs.some((graph) => graph.queries === digest && graph.type.endsWith("/customXml"))) {
    return true;
  }
  return (
    context.options?.powerQuery !== undefined &&
    (snapshot.workbook.queries ?? []).some((saved) => saved.name === query)
  );
}

/**
 * The tables of the new model by what Excel calls them. A table of the file's own model keeps its
 * name there, whatever the worksheet table is called now.
 */
function named_tables(
  snapshot: WorkbookSnapshot,
  cells: XlsxStoreCells,
): { tables: SlopModelTable[]; worksheet: Map<string, WorkbookTable> } {
  const kept = snapshot.workbook.xlsxSource?.graphs.find((graph) => graph.dataModel)?.dataModel;
  const excel_names = new Map(kept?.tables.map((table) => [table.worksheetTable, table.name]));
  const on_sheets = snapshot.sheets.flatMap((sheet) => sheet.tables ?? []);
  const worksheet = new Map(
    on_sheets.flatMap((table) => (cells.modelTableIds.has(table.id) ? [[table.id, table]] : [])),
  );
  const excel_tables = new Map(
    [...worksheet.values()].map((table) => [
      excel_names.get(table.id) ?? name_in_model(table.name),
      table,
    ]),
  );
  const stored = snapshot.workbook.dataModel?.storedTables ?? [];
  const columns_of = Map.groupBy(kept?.columns ?? [], (column) => column.table);
  const tables = slopModelTables(excel_tables, stored).map((table) => ({
    ...table,
    namesAtOpening: columns_of.get(table.id)?.map((column) => column.name) ?? [],
  }));
  // The tables of deleted sheets. Excel's model keeps them, and its relationships and pivots too.
  const present = new Set(on_sheets.map((table) => table.id));
  for (const { worksheetTable: id, worksheetTableName: name, name: excelName } of kept?.tables ??
    []) {
    if (id === undefined || name === undefined || present.has(id)) continue;
    const known = columns_of.get(id) ?? [];
    const columns = known.map((column) => ({ id: column.column, name: column.name }));
    tables.push({ id, name, excelName, columns, namesAtOpening: [] });
  }
  return { tables, worksheet };
}

/**
 * The model of `snapshot` when it can be written as Excel's own, or
 * undefined with a warning when it cannot.
 */
export function prepareDataModel(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  cells: XlsxStoreCells,
): DataModelPlan | undefined {
  const source = snapshot.workbook.xlsxSource;
  const part = excel_model_part(snapshot);
  const bytes = source && part !== undefined ? retainedPartBytes(source, part) : undefined;
  const refuse = (reason: string) => {
    for (const table of snapshot.workbook.dataModel?.storedTables ?? []) {
      model_loss(context, `Excel's data model loses the table ${table.name}.`);
    }
    if (part !== undefined)
      excelModelLost(context, part, "Excel can't hold the model as it is now");
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The data model was not written as an Excel data model; Sheetwrite metadata keeps it. ${reason}`,
    });
    return undefined;
  };

  let model: NewExcelModel | undefined;
  try {
    model = cells.newModel(bytes, context.limits.maxEntryUncompressedBytes);
  } catch (error) {
    if (!isDamagedModel(error)) throw error;
    return refuse(`The model of the opened file can't be read (${error.message}).`);
  }
  if (model === undefined) return undefined;
  const written = model.queries().filter((query) => query_written(snapshot, context, query));
  const { tables, worksheet } = named_tables(snapshot, cells);
  const plan = model.plan(tables, snapshot.workbook.dataModel, written);
  if ("refused" in plan) return refuse(plan.refused.join(" "));

  for (const loss of plan.losses) model_loss(context, loss);
  const filled = new Set(
    (snapshot.workbook.queries ?? []).flatMap((query) =>
      query.output ? [query.output.table] : [],
    ),
  );
  return {
    model,
    plan,
    retained: retainedModelConnections(snapshot, context),
    worksheet,
    queryTables: new Set([...worksheet.keys()].filter((id) => filled.has(id))),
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

/**
 * The names and types of Excel's own model, with the IDs by which the workbook's pivots name its
 * tables and columns. No cell counts here: Excel looks at them at the next Refresh All.
 */
function model_of_names(
  kept: XlsxSourceDataModel,
  excel_columns: ReadonlyMap<string, readonly ExcelColumn[]>,
  summaries: readonly ExcelSummary[],
  snapshot: WorkbookSnapshot,
): { readonly model: ModelNames; readonly positions: ReadonlyMap<string, number> } {
  const data_model = snapshot.workbook.dataModel;
  const sources = new Map(
    snapshot.sheets.flatMap((sheet) =>
      (sheet.tables ?? []).map((table): [string, WorkbookTable] => [table.id, table]),
    ),
  );
  const positions = new Map<string, number>();
  const names = [...excel_columns.keys()];
  const tables = names.map((name, position): ModelNames["tables"][number] => {
    const listed = kept.tables.find((table) => table.name === name);
    const stored_table = data_model?.storedTables?.find(
      (table) => table.source.table === (listed?.id ?? name),
    );
    const id = listed?.worksheetTable ?? stored_table?.id;
    if (id !== undefined) positions.set(id, position);
    const source = sources.get(id ?? "");
    // The table of a deleted sheet: its pivots name its columns as they were at import.
    const needed = kept.needs.flatMap((need) =>
      need.table === id && need.name !== undefined ? [{ id: need.column, name: need.name }] : [],
    );
    const ids = new Map(
      [
        ...(source?.columns ?? stored_table?.columns ?? needed),
        ...(data_model?.calculatedColumns ?? []).filter((column) => column.table === id),
      ].map((column) => [column.name.toLowerCase(), column.id]),
    );
    const columns = (excel_columns.get(name) ?? []).map((column): ModelNameColumn => {
      const column_id = ids.get(column.name.toLowerCase());
      const named = id === undefined || column_id === undefined ? {} : { id: column_id };
      return { ...column, ...named };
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
  excel?: SlopExcelModel,
): WorkbookWriteHook {
  const retained = retainedModelConnections(snapshot, context);
  if (retained?.modelConnectionId === undefined) return preserved;
  if (!excel?.columns) {
    return { ...preserved, modelPivot: () => "the tables in Excel's data model can't be read" };
  }
  const { columns, summaries } = excel;
  const { model: names, positions } = model_of_names(kept, columns, summaries, snapshot);
  const { model: _model, ...pivots } = written_pivots(
    snapshot,
    content,
    names,
    positions,
    retained.modelConnectionId,
  );
  return { ...preserved, ...pivots };
}

/** Whether the save writes the queries of the opened file as they were, and no others. */
function queries_stay(snapshot: WorkbookSnapshot): boolean {
  const digest = queriesDigest(snapshot.workbook.queries);
  const kept = (snapshot.workbook.xlsxSource?.graphs ?? []).filter(({ queries }) => queries);
  return kept.length === 0
    ? !snapshot.workbook.queries?.length
    : kept.every(({ queries }) => queries === digest);
}

/** The columns that pivots summarize, by the names of the model. */
function summaries_of(
  tables: readonly { readonly name: string; readonly columns: readonly { name: string }[] }[],
  measures: readonly ModelImplicitMeasure[] | undefined,
): ExcelModelSummary[] {
  return (measures ?? []).map(({ name, table, column, aggregation: summary }) => ({
    name,
    table: tables[table]?.name ?? "",
    column: tables[table]?.columns[column]?.name ?? "",
    summary,
  }));
}

/**
 * `preserved` with other measures in Excel's data model, whose other files stay as Excel wrote
 * them. Undefined if something else of the model was changed too.
 */
// Really wanted: the XLSX writer in Rust, which decides this by itself.
export function slopWithChangedMeasures(
  preserved: WorkbookWriteHook,
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  context: XlsxCodecContext,
  cells: XlsxStoreCells,
  excel: SlopExcelModel,
): WorkbookWriteHook | undefined {
  const { keptDataModel: kept } = preserved;
  const source = snapshot.workbook.xlsxSource;
  const part = excel_model_part(snapshot);
  const connection = retainedModelConnections(snapshot, context)?.modelConnectionId;
  const is_possible =
    kept && source && part !== undefined && excel.columns && connection !== undefined;
  if (!is_possible || !queries_stay(snapshot)) return undefined;
  const model = cells.newModel(
    retainedPartBytes(source, part),
    context.limits.maxEntryUncompressedBytes,
  );
  if (model === undefined) return undefined;

  const names = model_of_names(kept, excel.columns, excel.summaries, snapshot);
  const { model: written, ...pivots } = written_pivots(
    snapshot,
    content,
    { ...names.model, takesMeasures: true },
    names.positions,
    connection,
  );
  const lost = model.changeMeasures(
    named_tables(snapshot, cells).tables,
    snapshot.workbook.dataModel,
    model.queries().filter((query) => query_written(snapshot, context, query)),
    summaries_of(written.tables, written.implicitMeasures),
  );
  if (lost === undefined) return undefined;
  for (const name of lost) {
    model_loss(context, `Excel's data model loses the key performance indicator of ${name}.`);
  }
  return {
    ...preserved,
    ...pivots,
    *parts() {
      for (const kept_part of preserved.parts?.() ?? []) {
        yield kept_part.name === part ? { name: part, written: model } : kept_part;
      }
    },
  };
}

const COLUMN_TYPES = {
  text: "text",
  whole: "wholeNumber",
  decimal: "decimalNumber",
  currency: "decimalNumber",
  date: "date",
  boolean: "boolean",
} as const satisfies Record<string, ModelColumnType>;

/** The new model as pivots name it, and each table's position by its stable ID. */
function names_of_plan(plan: ExcelModelPlan): {
  readonly names: ModelNames;
  readonly positions: ReadonlyMap<string, number>;
} {
  const position = (name: string) => plan.tables.findIndex((table) => table.name === name);
  return {
    names: {
      tables: plan.tables.map(({ name, columns }) => ({
        name,
        columns: columns.map((column) => ({ ...column, type: COLUMN_TYPES[column.type] })),
      })),
      relationships: plan.relationships.map(({ fromTable: from, toTable: to, active }) => ({
        fromTable: position(from),
        toTable: position(to),
        active,
      })),
      measures: plan.measures.map(({ name, table }) => ({ name, table: position(table) })),
    },
    positions: new Map(
      plan.tables.flatMap(({ id }, index) => (id === undefined ? [] : [[id, index]])),
    ),
  };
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
  { model, plan, retained, worksheet }: DataModelPlan,
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
  context: XlsxCodecContext,
): WorkbookWriteHook {
  const queries = new Map((preserved?.queryConnections ?? []).map((entry) => [entry.table, entry]));
  const new_queries = new Map<string, ExcelModelQuery>();
  const ranges = new Set([...worksheet.values()].map((table) => table.name.toLowerCase()));
  const tables = plan.tables.map(({ id = "", name, query: before }): ModelTable => {
    const saved = queries.get(id);
    let query = before && {
      ...before,
      connection: retained?.queryNames.get(before.dataSource.toLowerCase()) || before.connection,
    };
    if (saved?.inModel && saved.member !== before?.name) {
      query = {
        name: saved.member,
        connection: queryConnectionName(saved.member),
        dataSource: derived_guid(`data source ${saved.member}`),
      };
      new_queries.set(name, { ...query, connection: name_in_model(query.connection) });
    }
    const on_sheet = worksheet.get(id);
    const range = on_sheet?.name ?? free_range_name(name, ranges);
    return { name, query, worksheet: on_sheet, range };
  });
  // Replacing a kept connections part keeps its relationship and content type; a retained one
  // the save drops (its queries changed) needs both again.
  const own = (preserved?.workbookRelationships ?? []).some((relationship) =>
    relationship.type.endsWith("/connections"),
  );
  const kept = own && retained ? keptConnections(retained, preserved?.queryConnections ?? []) : [];
  const taken = new Set(kept.map((connection) => Number(xmlAttribute(connection, "id"))));
  let connection_id = retained?.modelConnectionId ?? MODEL_CONNECTION_ID;
  while (taken.has(connection_id)) connection_id += 1;

  const { names, positions } = names_of_plan(plan);
  const { model: written, ...pivots } = written_pivots(
    snapshot,
    content,
    names,
    positions,
    connection_id,
  );
  model.build(summaries_of(plan.tables, written.implicitMeasures), new_queries);
  const connections = connections_xml(
    tables,
    connection_id,
    (preserved?.queryConnections ?? []).filter((query) => !query.inModel),
    kept,
  );
  // Only the old model's connections used its hidden names, and none of those is kept.
  const other_names = (preserved?.definedNames ?? []).filter(
    (element) => !element.startsWith('<definedName name="_xlcn.'),
  );
  const defined_names = tables.flatMap((table) => {
    if (table.query) return [];
    const name = escapeXml(`_xlcn.${table_connection_name(table)}`);

    // As Excel does for a deleted table: the name stays and names nothing.
    const source = escapeXml(table.range) + (table.worksheet ? "[]" : "");
    return [`<definedName name="${name}" hidden="1">${source}</definedName>`];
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
    definedNames: [...other_names, ...defined_names],
    ...pivots,
    workbookExtensions: [...(preserved?.workbookExtensions ?? []), extension_xml(tables, plan)],
    queryTable(table) {
      const binding = connections.bindings.get(table.id);
      if (binding) return binding;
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
      yield { name: "xl/model/item.data", written: model };
    },
  };
}
