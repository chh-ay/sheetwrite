/*
 * The workbook connection of a saved query whose output table is filled from
 * Power Query (ECMA-376 Part 1, 18.13): an OLE DB connection to the query in
 * the workbook's mashup. The Power Query writer writes it, and so does the
 * data model writer when it owns `connections.xml`.
 */

import { escapeXml } from "./xml.js";

/** The connection string Excel writes for a workbook query, followed by the query name. */
export const MASHUP_PROVIDER = "Provider=Microsoft.Mashup.OleDb.1;Data Source=$Workbook$;Location=";
/** ECMA-376 `ST_ConnectionType`: 5 is an OLE DB data source. */
const OLE_DB_CONNECTION = 5;

/**
 * A saved query that fills an output table, for the writer of
 * `connections.xml`: its name in the mashup, the table and whether the data
 * model loads that table too.
 */
export interface QueryConnection {
  readonly member: string;
  readonly table: string;
  readonly inModel: boolean;
}

/**
 * The `Location=` of a Power Query connection string, the query it runs, or
 * undefined for another provider. OLE DB quotes a value that holds `;` or
 * quotes, doubling its quotes.
 */
export function mashupLocation(connection: string): string | undefined {
  if (!connection.startsWith(MASHUP_PROVIDER)) return undefined;
  const rest = connection.slice(MASHUP_PROVIDER.length);
  if (rest.startsWith('"')) {
    let value = "";
    for (let index = 1; index < rest.length; index += 1) {
      const character = rest.charAt(index);
      if (character !== '"') value += character;
      else if (rest.charAt(index + 1) === '"') {
        value += '"';
        index += 1;
      } else return value;
    }
    return undefined;
  }
  const end = rest.indexOf(";");
  return end < 0 ? rest : rest.slice(0, end);
}

/** The name Excel gives a workbook query's connection. */
export function queryConnectionName(member: string): string {
  return `Query - ${member}`;
}

/** The description Excel gives a workbook query's connection. */
export function queryConnectionDescription(member: string): string {
  return `Connection to the '${member}' query in the workbook.`;
}

/** The `<connection>` with `id` through which an output table refreshes from query `member`. */
export function queryConnectionXml(id: number, member: string): string {
  return `<connection id="${id}" keepAlive="1" name="${escapeXml(queryConnectionName(member))}" description="${escapeXml(queryConnectionDescription(member))}" type="${OLE_DB_CONNECTION}" refreshedVersion="8" background="1" saveData="1"><dbPr connection="${escapeXml(`${MASHUP_PROVIDER}${member};Extended Properties=""`)}" command="${escapeXml(`SELECT * FROM [${member}]`)}"/></connection>`;
}
