/*
 * The inactive relationships of an Excel data model, read from
 * `xl/model/item.data`. `workbook.xml` lists only the active ones
 * (`x15:modelRelationships`). Excel keeps every relationship in the
 * definition of its many-side table (`<Table>.<n>.dim.xml`, an Analysis
 * Services dimension with `ddl300_300:Relationships`), and a measure group
 * (`<Table>.<n>.det.xml`) refers by `RelationshipID` to each active
 * relationship of its table; an inactive one has no such reference. This was
 * read from files saved by Excel 16.0.20625 on Windows.
 */

import { readBackupFiles } from "./backup-read.js";

/** A relationship of Excel's model, by model table and column names. */
export interface ExcelRelationshipNames {
  readonly fromTable: string;
  readonly fromColumn: string;
  readonly toTable: string;
  readonly toColumn: string;
}

const DIMENSION = /\\[^\\]+\.\d+\.dim\.xml$/iu;
const MEASURE_GROUP = /\\[^\\]+\.\d+\.det\.xml$/iu;
const DECODER = new TextDecoder("utf-8");

function unescape_xml(value: string): string {
  return value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&amp;", "&");
}

/** A dimension's name and its attributes' names, by ID. */
interface Dimension {
  readonly name: string;
  readonly attributes: ReadonlyMap<string, string>;
}

/** One relationship end: the dimension and attribute it names, by ID. */
function relationship_end(xml: string, end: "From" | "To"): [string, string] | undefined {
  const element = new RegExp(
    `<(?:\\w+:)?${end}RelationshipEnd>[\\s\\S]*?<DimensionID>([^<]*)</DimensionID>[\\s\\S]*?<AttributeID>([^<]*)</AttributeID>`,
    "u",
  ).exec(xml);
  return element === null ? undefined : [element[1] ?? "", element[2] ?? ""];
}

/**
 * The inactive relationships of the data model in `part`, Excel's
 * `item.data`, or undefined when its table definitions cannot be read.
 * `maxBytes` bounds the definitions' size.
 */
export function readExcelInactiveRelationships(
  part: Uint8Array,
  maxBytes: number,
): ExcelRelationshipNames[] | undefined {
  const dimensions = readBackupFiles(part, (path) => DIMENSION.test(path), maxBytes);
  const groups = readBackupFiles(part, (path) => MEASURE_GROUP.test(path), maxBytes);
  if (dimensions === undefined || groups === undefined) return undefined;
  const active = new Set(
    groups.flatMap((group) =>
      [...DECODER.decode(group).matchAll(/<(?:\w+:)?RelationshipID>([^<]*)</gu)].map(
        (match) => match[1] ?? "",
      ),
    ),
  );
  const by_id = new Map<string, Dimension>();
  const relationships: { id: string; from: [string, string]; to: [string, string] }[] = [];
  for (const file of dimensions) {
    const xml = DECODER.decode(file);
    const head = /<Dimension>\s*<Name>([^<]*)<\/Name>\s*<ID>([^<]*)<\/ID>/u.exec(xml);
    if (head === null) continue;
    const attributes = new Map(
      [...xml.matchAll(/<Attribute>\s*<Name>([^<]*)<\/Name>\s*<ID>([^<]*)<\/ID>/gu)].map(
        (match) => [unescape_xml(match[2] ?? ""), unescape_xml(match[1] ?? "")] as const,
      ),
    );
    by_id.set(unescape_xml(head[2] ?? ""), { name: unescape_xml(head[1] ?? ""), attributes });
    for (const [element] of xml.matchAll(/<(\w+:)?Relationship>[\s\S]*?<\/\1?Relationship>/gu)) {
      const id = /<ID>([^<]*)<\/ID>/u.exec(element)?.[1];
      const from = relationship_end(element, "From");
      const to = relationship_end(element, "To");
      if (id !== undefined && from !== undefined && to !== undefined) {
        relationships.push({ id, from, to });
      }
    }
  }
  return relationships.flatMap(({ id, from, to }) => {
    if (active.has(id)) return [];
    const from_dimension = by_id.get(unescape_xml(from[0]));
    const to_dimension = by_id.get(unescape_xml(to[0]));
    const from_column = from_dimension?.attributes.get(unescape_xml(from[1]));
    const to_column = to_dimension?.attributes.get(unescape_xml(to[1]));
    if (from_dimension === undefined || to_dimension === undefined) return [];
    if (from_column === undefined || to_column === undefined) return [];
    return [
      {
        fromTable: from_dimension.name,
        fromColumn: from_column,
        toTable: to_dimension.name,
        toColumn: to_column,
      },
    ];
  });
}
