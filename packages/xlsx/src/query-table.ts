import type { WorkbookTable, XlsxSourceLinks } from "@sheetwrite/core";
import { workbookTableNameKey } from "@sheetwrite/core/codec";

import { elementXml } from "./chart-xml.js";
import { MAIN_NS, RELATIONSHIPS_NS } from "./format.js";
import {
  decodeXstring,
  escapeXml,
  withXmlAttributes,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
} from "./xml.js";

// The writer emits queryTable parts for every table binding, so these stay
// outside the lazily loaded Power Query module.
export const QUERY_TABLE_REL = `${RELATIONSHIPS_NS}/queryTable`;
export const QUERY_TABLE_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.queryTable+xml";

const utf8 = new TextEncoder();

/**
 * Binding of one output table to its connection, for the writer's table part:
 * a new queryTable part for a saved query's connection, or a queryTable part
 * kept from the imported file with the `queryTableField` id of each column.
 */
export type QueryTableBinding =
  | { readonly connectionId: number }
  | { readonly part: Uint8Array; readonly fieldIds: readonly number[] };

/**
 * The queryTable part of `table`, the `queryTableFieldId` of each of its
 * columns, and for a new part its name, `ExternalData_<number>`. Excel finds a
 * query table's cells through a hidden sheet-level defined name of that name;
 * a kept part's name comes back from the imported file's defined names.
 */
export function queryTablePart(
  table: WorkbookTable,
  number: number,
  binding: QueryTableBinding,
): {
  readonly xml: Uint8Array;
  readonly fieldIds: readonly number[];
  readonly name: string | undefined;
} {
  if ("part" in binding) return { xml: binding.part, fieldIds: binding.fieldIds, name: undefined };
  // Each table column maps to the query's result column of the same position.
  const fields = table.columns
    .map(
      (column, index) =>
        `<queryTableField id="${index + 1}" name="${escapeXml(column.name)}" tableColumnId="${index + 1}"/>`,
    )
    .join("");
  const name = `ExternalData_${number}`;

  return {
    xml: utf8.encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><queryTable xmlns="${MAIN_NS}" name="${name}" connectionId="${binding.connectionId}"><queryTableRefresh nextId="${table.columns.length + 1}"><queryTableFields count="${table.columns.length}">${fields}</queryTableFields></queryTableRefresh></queryTable>`,
    ),
    fieldIds: table.columns.map((_column, index) => index + 1),
    name,
  };
}

/** The `queryTableField`s of a queryTable part that fill a table column, in document order. */
function filling_fields(root: XmlElement): XmlElement[] {
  return [...xmlDescendants(root, "queryTableField")].filter(
    (field) => Number(xmlAttribute(field, "tableColumnId") ?? "0") > 0,
  );
}

/**
 * The table of `tables` that an imported queryTable part fills, and the
 * column each of its filling fields names, or undefined when one is missing.
 */
export function queryTableLinks(
  tableRoot: XmlElement,
  queryRoot: XmlElement,
  tables: readonly WorkbookTable[],
): XlsxSourceLinks | undefined {
  const name = xmlAttribute(tableRoot, "displayName") ?? xmlAttribute(tableRoot, "name");
  const key = name === undefined ? undefined : workbookTableNameKey(decodeXstring(name));
  const table = tables.find((candidate) => workbookTableNameKey(candidate.name) === key);
  if (!table) return undefined;
  const native_ids = xmlChildren(
    xmlChild(tableRoot, "tableColumns") ?? tableRoot,
    "tableColumn",
  ).map((column) => xmlAttribute(column, "id"));
  const columns: string[] = [];
  for (const field of filling_fields(queryRoot)) {
    const column = table.columns[native_ids.indexOf(xmlAttribute(field, "tableColumnId"))];
    if (!column) return undefined;
    columns.push(column.id);
  }
  return { table: table.id, columns };
}

/**
 * A kept queryTable part for `table`, its fields renumbered to the written
 * table's columns, or why it is dropped: each column must still be filled by
 * the field that filled it on import.
 */
export function keptQueryTable(
  bytes: Uint8Array,
  root: XmlElement,
  links: XlsxSourceLinks | undefined,
  table: WorkbookTable | undefined,
): QueryTableBinding | string {
  if (!table || table.id !== links?.table) return "its table was removed";
  const fields = filling_fields(root);
  if (fields.length !== links.columns?.length) return "its fields no longer match its table";
  const field_ids = table.columns.map(() => 0);
  const column_ids = new Map<XmlElement, string>();
  for (const [index, field] of fields.entries()) {
    const column = table.columns.findIndex((candidate) => candidate.id === links.columns?.[index]);
    const id = Number(xmlAttribute(field, "id"));
    if (column < 0 || !Number.isInteger(id) || id < 1) return "a column it fills left its table";
    field_ids[column] = id;
    column_ids.set(field, String(column + 1));
  }
  if (field_ids.includes(0)) return "its table has a column that the query does not fill";
  const updated = withXmlAttributes(root, (element) => {
    const column = column_ids.get(element);
    return column === undefined ? undefined : { tableColumnId: column };
  });
  return {
    part:
      updated === root
        ? bytes
        : utf8.encode(
            `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>${elementXml(updated)}`,
          ),
    fieldIds: field_ids,
  };
}
