/*
 * A workbook opened from an Excel file that had a data model keeps that
 * file's `connections.xml` as a retained part (preservation.ts). When every
 * connection in it belongs to the data model (the model connection and the
 * worksheet table connections Excel adds for its model tables), export
 * writes its own model and connections instead, keeping the model
 * connection's ID, which kept OLAP pivot caches name ([MS-XLSX] 2.6.124,
 * 2.6.128).
 */

import type { WorkbookSnapshot } from "@sheetwrite/core";

import { retainedPartBytes } from "../preservation.js";
import type { XlsxCodecContext } from "../resources.js";
import {
  decodeXstring,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
} from "../xml.js";

/** The data model connections of a retained `connections.xml`. */
export interface RetainedModelConnections {
  /** The model connection's ID, which kept model pivot caches name. */
  readonly modelConnectionId: number;
  /** Names of the worksheet tables Excel loaded into its model, lower-cased. */
  readonly tableNames: ReadonlySet<string>;
}

/** The `x15:connection` extension of a connection, if it has one. */
function x15_connection(connection: XmlElement): XmlElement | undefined {
  for (const extension of xmlChildren(xmlChild(connection, "extLst") ?? connection, "ext")) {
    const found = xmlChild(extension, "connection");
    if (found) return found;
  }
  return undefined;
}

/** The connection string of a workbook query's connection starts with its provider. */
const MASHUP_CONNECTION = /^Provider=Microsoft\.Mashup\.OleDb\.1;/u;

/**
 * Whether `connection` belongs to a workbook query: the connection that
 * names a model table's data source (type 100 with the data source's ID),
 * or the OLE DB connection that fills an output table. The export writes
 * both again from the saved queries.
 */
function is_query_connection(connection: XmlElement, extension: XmlElement | undefined): boolean {
  if (xmlAttribute(connection, "type") === "100") {
    return (extension && xmlAttribute(extension, "id")) !== undefined;
  }
  const database = xmlChild(connection, "dbPr");
  return MASHUP_CONNECTION.test(database ? (xmlAttribute(database, "connection") ?? "") : "");
}

/**
 * The retained connections when each of them belongs to the data model or
 * to a workbook query, which the export writes again; `other` when one
 * does not (an external source), and undefined when the workbook keeps no
 * connections part.
 */
export function retainedModelConnections(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): RetainedModelConnections | "other" | undefined {
  const source = snapshot.workbook.xlsxSource;
  const graph = source?.graphs.find((entry) => entry.type.endsWith("/connections"));
  if (!source || !graph) return undefined;
  const bytes = retainedPartBytes(source, graph.target);
  if (!bytes) return "other";
  const root = parseXml(bytes, graph.target, context);
  let model_connection: number | undefined;
  const table_names = new Set<string>();
  for (const connection of xmlChildren(root, "connection")) {
    const extension = x15_connection(connection);
    if (extension && xmlAttribute(extension, "model") === "1") {
      // The model connection queries the whole model (command type 1); the
      // others fill a worksheet table from one model table.
      const database = xmlChild(connection, "dbPr");
      if (database && xmlAttribute(database, "commandType") === "1") {
        model_connection = Number(xmlAttribute(connection, "id"));
      }
      continue;
    }
    if (is_query_connection(connection, extension)) continue;
    // Excel names each model table's connection extension after the worksheet table.
    const table = extension && xmlChild(extension, "rangePr") && xmlAttribute(extension, "id");
    if (xmlAttribute(connection, "type") !== "102" || !table) return "other";
    table_names.add(decodeXstring(table).toLowerCase());
  }
  if (model_connection === undefined || !Number.isSafeInteger(model_connection)) return "other";
  return { modelConnectionId: model_connection, tableNames: table_names };
}
