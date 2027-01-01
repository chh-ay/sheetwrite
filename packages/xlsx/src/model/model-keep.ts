import type {
  WorkbookSnapshot,
  XlsxSourceDataModel,
  XlsxSourceDefinedName,
  XlsxSourceModelTable,
  XlsxSourcePart,
} from "@sheetwrite/core";

import { dataModelElement, type ExcelModelTables, listedRelationships } from "../data-model.js";
import { relationshipTypeMatches } from "../opc.js";
import type { PivotReadResult } from "../pivot.js";
import { admitPreserved } from "../preservation.js";
import { modelDigest, modelNeeds } from "../query-digest.js";
import type { LoadedWorkbookPackage } from "../reader-package.js";
import type { XlsxCodecContext } from "../resources.js";
import {
  decodeXstring,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
} from "../xml.js";

/*
 * The parts of import that only a workbook with Excel's data model needs:
 * the worksheet tables a model table fills, and keeping Excel's model part
 * when Sheetwrite's model cannot hold it. Loaded only for such workbooks.
 */

/**
 * The worksheet table each model table fills, by model table name, as Excel
 * writes a query loaded to a table and to the data model: a connection to the
 * model table (`model="1"`, command type 3, the command its name) is the
 * connection of the worksheet table's queryTable part.
 */
export async function modelFilledTables(
  loaded: LoadedWorkbookPackage,
  connections: XmlElement,
  context: XlsxCodecContext,
): Promise<Map<string, string> | undefined> {
  const model_tables = new Map<string, string>();
  for (const connection of xmlChildren(connections, "connection")) {
    const database = xmlChild(connection, "dbPr");
    const id = xmlAttribute(connection, "id");
    const command = database && xmlAttribute(database, "command");
    const fills_table =
      database !== undefined &&
      xmlAttribute(database, "commandType") === "3" &&
      [...xmlDescendants(connection, "connection")].some(
        (extension) => xmlAttribute(extension, "model") === "1",
      );
    if (fills_table && id !== undefined && command !== undefined) {
      model_tables.set(id, decodeXstring(command));
    }
  }
  if (model_tables.size === 0) return undefined;
  const { packageFile: package_file, workbookRelationships: workbook_relationships } = loaded;
  const filled = new Map<string, string>();
  for (const sheet of workbook_relationships) {
    if (sheet.external || !relationshipTypeMatches(sheet.type, "worksheet")) continue;
    for (const table of package_file.relationships(sheet.target)) {
      if (table.external || !relationshipTypeMatches(table.type, "table")) continue;
      for (const query of package_file.relationships(table.target)) {
        if (query.external || !relationshipTypeMatches(query.type, "queryTable")) continue;
        if (package_file.contentType(query.target) === undefined) continue;
        const query_root = parseXml(
          await package_file.readBytes(query.target),
          query.target,
          context,
        );
        const model_table = model_tables.get(xmlAttribute(query_root, "connectionId") ?? "");
        if (model_table === undefined) continue;
        const table_root = parseXml(
          await package_file.readBytes(table.target),
          table.target,
          context,
        );
        const name = xmlAttribute(table_root, "displayName") ?? xmlAttribute(table_root, "name");
        if (name !== undefined) filled.set(model_table, decodeXstring(name));
      }
    }
  }
  return filled;
}

/** The worksheet columns that the model's objects and the pivots over it name, as they are called now. */
function named_columns(
  { sheets, workbook }: WorkbookSnapshot,
  needs: XlsxSourceDataModel["needs"],
): XlsxSourceDataModel["columns"] {
  const { relationships = [], dateTables = [], hierarchies = [] } = workbook.dataModel ?? {};
  const wanted = [
    ...relationships.flatMap(({ from, to }) => [from, to]),
    ...dateTables,
    ...hierarchies.flatMap(({ table, levels }) => levels.map((column) => ({ table, column }))),
    ...needs,
  ];
  return sheets
    .flatMap((sheet) => sheet.tables ?? [])
    .flatMap(({ id: table, columns }) => {
      const ids = new Set(wanted.flatMap((one) => (one.table === table ? [one.column] : [])));
      const named = columns.filter(({ id }) => ids.has(id));
      return named.map(({ id: column, name }) => ({ table, column, name }));
    });
}

/**
 * Keep the workbook's Excel data model part, which Sheetwrite's data model
 * cannot express, with what the workbook part says of the model: its
 * tables, those of `tables.modelOnly` marked, its active relationships, and
 * the hidden `_xlcn.` names of the worksheet tables it loads. Runs after the
 * queries are imported, as the digest covers them.
 */
export async function keepExcelModel(
  loaded: LoadedWorkbookPackage,
  snapshot: WorkbookSnapshot,
  tables: ExcelModelTables,
  pivotTables: PivotReadResult["tables"],
  context: XlsxCodecContext,
): Promise<void> {
  const { packageFile: package_file, workbookRoot: workbook_root } = loaded;
  const relationship = loaded.workbookRelationships.find(
    (candidate) => !candidate.external && relationshipTypeMatches(candidate.type, "powerPivotData"),
  );
  const target = relationship?.target;
  const content_type = target === undefined ? undefined : package_file.contentType(target);
  if (!relationship || target === undefined || content_type === undefined) return;

  const model = dataModelElement(workbook_root);
  const model_only = new Set(tables.modelOnly);
  const listed =
    model === undefined ? [] : xmlChildren(xmlChild(model, "modelTables") ?? model, "modelTable");
  const kept_tables = listed.flatMap((element): XlsxSourceModelTable[] => {
    const field = (key: string) => decodeXstring(xmlAttribute(element, key) ?? "");
    const name = field("name");
    if (name === "") return [];
    const worksheet_table = tables.worksheet.get(name);
    return [
      {
        id: field("id") || name,
        name,
        connection: field("connection"),
        ...(model_only.has(name) ? { modelOnly: true } : {}),
        ...(worksheet_table === undefined
          ? {}
          : { worksheetTable: worksheet_table.id, worksheetTableName: worksheet_table.name }),
      },
    ];
  });
  const table_ids = new Map(
    [...tables.worksheet.values()].map((table) => [`${table.name}[]`, table.id]),
  );
  const names = xmlChildren(
    xmlChild(workbook_root, "definedNames") ?? workbook_root,
    "definedName",
  ).flatMap((definition): XlsxSourceDefinedName[] => {
    const name = decodeXstring(xmlAttribute(definition, "name") ?? "");
    const formula = decodeXstring(definition.text).trim();
    if (!name.startsWith("_xlcn.") || formula === "") return [];
    const table = table_ids.get(formula);
    return [{ name, formula, ...(table === undefined ? {} : { worksheetTable: table }) }];
  });
  const relationships = listedRelationships(model && xmlChild(model, "modelRelationships")).filter(
    (entry) => Object.values(entry).every((name) => name !== ""),
  );

  const needs = modelNeeds(snapshot);
  const entry = await package_file.archive.stored(target);
  const part: XlsxSourcePart = Object.freeze({
    name: target,
    contentType: content_type,
    method: entry.method,
    crc32: entry.crc32,
    uncompressedSize: entry.uncompressedSize,
    data: entry.data.toBase64(),
  });
  const source = snapshot.workbook.xlsxSource;
  snapshot.workbook.xlsxSource = {
    parts: [...(source?.parts ?? []), part],
    graphs: [
      ...(source?.graphs ?? []),
      {
        owner: "workbook",
        type: relationship.type,
        target,
        dataModel: {
          digest: modelDigest(snapshot, kept_tables),
          tables: kept_tables,
          relationships,
          names,
          columns: named_columns(snapshot, needs),
          needs,
          pivots: [...pivotTables.values()].flatMap(({ pivot }) =>
            "model" in pivot.source ? [{ id: pivot.id }] : [],
          ),
        },
        parts: [target],
        dependencies: [],
      },
    ],
  };
  snapshot.workbook.xlsxSource = admitPreserved(snapshot, context, true);
}
