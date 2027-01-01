/*
 * A workbook opened from an Excel file that had a data model keeps that
 * file's `connections.xml` as a retained part (preservation.ts). A save that
 * writes the model anew also writes the connections that belong to it (the
 * model connection and those of its tables). It keeps the model connection's
 * ID, which kept OLAP pivot caches name ([MS-XLSX] 2.6.124, 2.6.128), and
 * every other connection, without those of queries that a saved query writes
 * again.
 */

import type { WorkbookSnapshot } from "@sheetwrite/core";

import { retainedPartBytes } from "../preservation.js";
import { mashupLocation, type QueryConnection } from "../query-connection.js";
import type { XlsxCodecContext } from "../resources.js";
import { parseXml, type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "../xml.js";

/** The data model connections of a retained `connections.xml`. */
export interface RetainedModelConnections {
  /** The model connection's ID, which kept model pivot caches name. */
  readonly modelConnectionId: number | undefined;
  /** The name of each connection whose query loads a model table, by its GUID in lower case. */
  readonly queryNames: ReadonlyMap<string, string>;
  /** Those that aren't the model's: of queries that fill worksheet tables, and of outside sources. */
  readonly others: readonly XmlElement[];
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

/** The connections that stay beside a new model: all others but those of `written` queries. */
export function keptConnections(
  retained: RetainedModelConnections,
  written: readonly QueryConnection[],
): XmlElement[] {
  const replaced = new Set<string | undefined>(written.map((query) => query.member));
  return retained.others.filter((connection) => {
    const query = connection_query(connection);
    return query === undefined || !replaced.has(query);
  });
}

/** Undefined when the workbook keeps no connections part that can be read. */
export function retainedModelConnections(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): RetainedModelConnections | undefined {
  const source = snapshot.workbook.xlsxSource;
  const graph = source?.graphs.find((entry) => entry.type.endsWith("/connections"));
  if (!source || !graph) return undefined;
  const bytes = retainedPartBytes(source, graph.target);
  if (!bytes) return undefined;
  const root = parseXml(bytes, graph.target, context);
  let model_connection: number | undefined;
  const query_names = new Map<string, string>();
  const others: XmlElement[] = [];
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
    if (type === "100" && extension_id !== undefined) {
      query_names.set(extension_id.toLowerCase(), xmlAttribute(connection, "name") ?? "");
      continue;
    }
    // Excel names each model table's connection extension after the worksheet table.
    if (type === "102" && extension && xmlChild(extension, "rangePr") && extension_id) continue;
    // The root's namespaces go along, because the export writes a root of its own.
    const attributes = { ...connection.attributes, ...root.attributes, ...connection.attributes };
    others.push({ ...connection, attributes });
  }
  return {
    modelConnectionId: Number.isSafeInteger(model_connection) ? model_connection : undefined,
    queryNames: query_names,
    others,
  };
}
