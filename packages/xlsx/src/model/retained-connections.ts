/*
 * A workbook opened from an Excel file that had a data model keeps that
 * file's `connections.xml` as a retained part (preservation.ts). When every
 * connection in it belongs to the data model (the model connection and the
 * worksheet table connections Excel adds for its model tables) or to a
 * workbook query, export writes its own model and connections instead. It
 * keeps the model connection's ID, which kept OLAP pivot caches name
 * ([MS-XLSX] 2.6.124, 2.6.128), and the connections of queries that no saved
 * query writes again.
 */

import type { WorkbookSnapshot } from "@sheetwrite/core";

import { retainedPartBytes } from "../preservation.js";
import { mashupLocation, type QueryConnection } from "../query-connection.js";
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
  /** The OLE DB connections through which workbook queries fill worksheet tables. */
  readonly queries: readonly XmlElement[];
  /** Whether there are connections of another kind, such as an external source. */
  readonly hasOthers: boolean;
}

/** The `x15:connection` extension of a connection, if it has one. */
function x15_connection(connection: XmlElement): XmlElement | undefined {
  for (const extension of xmlChildren(xmlChild(connection, "extLst") ?? connection, "ext")) {
    const found = xmlChild(extension, "connection");
    if (found) return found;
  }
  return undefined;
}

/** The workbook query that `connection` runs. */
function connection_query(connection: XmlElement): string | undefined {
  const database = xmlChild(connection, "dbPr");
  return mashupLocation((database && xmlAttribute(database, "connection")) ?? "");
}

/**
 * The query connections that none of `written` replaces: a query that did not
 * become a saved query, or any query when the export has no codec.
 */
export function keptQueryConnections(
  retained: RetainedModelConnections,
  written: readonly QueryConnection[],
): XmlElement[] {
  const replaced = new Set(written.map((query) => query.member));
  return retained.queries.filter((connection) => !replaced.has(connection_query(connection) ?? ""));
}

/**
 * The retained connections of the data model and of workbook queries; `other`
 * when none is the model's, and undefined when the workbook keeps no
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
  const queries: XmlElement[] = [];
  let has_others = false;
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
    const type = xmlAttribute(connection, "type");
    const extension_id = extension && xmlAttribute(extension, "id");
    // The data source of a model table that a workbook query loads.
    if (type === "100" && extension_id !== undefined) continue;
    if (connection_query(connection) !== undefined) {
      // The root's namespaces go along, because the export writes a root of its own.
      const attributes = { ...connection.attributes, ...root.attributes, ...connection.attributes };
      queries.push({ ...connection, attributes });
      continue;
    }
    // Excel names each model table's connection extension after the worksheet table.
    const table = extension && xmlChild(extension, "rangePr") && extension_id;
    if (type !== "102" || !table) {
      has_others = true;
      continue;
    }
    table_names.add(decodeXstring(table).toLowerCase());
  }
  if (model_connection === undefined || !Number.isSafeInteger(model_connection)) return "other";
  return {
    modelConnectionId: model_connection,
    tableNames: table_names,
    queries,
    hasOthers: has_others,
  };
}
