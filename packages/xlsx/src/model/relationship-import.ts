/*
 * What import reads from the table definitions of an Excel data model in
 * `xl/model/item.data`: the inactive relationships, the date tables and the
 * calculated columns. `workbook.xml` lists only the active relationships
 * (`x15:modelRelationships`). Excel keeps every relationship in the
 * definition of its many-side table (`<Table>.<n>.dim.xml`, an Analysis
 * Services dimension with `ddl300_300:Relationships`), and a measure group
 * (`<Table>.<n>.det.xml`) refers by `RelationshipID` to each active
 * relationship of its table; an inactive one has no such reference. A table
 * marked as a date table is a dimension of type `Time` whose date column is
 * the attribute of type `Date`. A calculated column is an attribute whose
 * key binds to its DAX expression (`ddl200_200:ExpressionBinding`). This was
 * read from files saved by Excel 16.0.20625 on Windows.
 */

import { readBackupFiles } from "./backup-read.js";
import type { ModelColumnType } from "./item-data.js";
import type { ExcelMeasure } from "./measure-import.js";

/** A relationship of Excel's model, by model table and column names. */
export interface ExcelRelationshipNames {
  readonly fromTable: string;
  readonly fromColumn: string;
  readonly toTable: string;
  readonly toColumn: string;
}

/** A date table of Excel's model and its date column, by model table and column names. */
export interface ExcelDateTableNames {
  readonly table: string;
  readonly column: string;
}

/** A hierarchy of Excel's model, by model table name, its name, and its levels' column names. */
export interface ExcelHierarchyNames {
  readonly table: string;
  readonly name: string;
  /** Outermost first. */
  readonly levels: string[];
}

/** What the table definitions of Excel's model hold beyond `workbook.xml`. */
export interface ExcelTableDefinitions {
  readonly inactiveRelationships: ExcelRelationshipNames[];
  readonly dateTables: ExcelDateTableNames[];
  /** The calculated columns, each as a measure of its table would be: name, table and DAX. */
  readonly calculatedColumns: ExcelMeasure[];
  readonly hierarchies: ExcelHierarchyNames[];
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

/** The name of the date attribute of a dimension of type `Time`, by its XML. */
function date_attribute(xml: string): string | undefined {
  const type = /<MiningModelID\/>\s*<Type>([^<]*)<\/Type>/u.exec(xml)?.[1];
  if (type !== "Time") return undefined;
  for (const [, body = ""] of xml.matchAll(/<Attribute>([\s\S]*?)<\/Attribute>/gu)) {
    if (/<Type(?: [^>]*)?>([^<]*)<\/Type>/u.exec(body)?.[1] !== "Date") continue;
    const name = /^\s*<Name>([^<]*)<\/Name>/u.exec(body)?.[1];
    if (name !== undefined) return unescape_xml(name);
  }
  return undefined;
}

/**
 * The calculated columns of a dimension, by its XML: each attribute whose
 * key Excel binds to an expression, with that expression.
 */
function calculated_columns(xml: string, table: string): ExcelMeasure[] {
  const columns: ExcelMeasure[] = [];
  for (const [, body = ""] of xml.matchAll(/<Attribute>([\s\S]*?)<\/Attribute>/gu)) {
    const expression =
      /<KeyColumn>[\s\S]*?ExpressionBinding"[^>]*>\s*<Expression>([\s\S]*?)<\/Expression>/u.exec(
        body,
      )?.[1];
    const name = /^\s*<Name>([^<]*)<\/Name>/u.exec(body)?.[1];
    if (expression === undefined || name === undefined) continue;
    columns.push({ name: unescape_xml(name), table, expression: unescape_xml(expression) });
  }
  return columns;
}

/**
 * The hierarchies of a dimension, by its XML: each one's name and the
 * columns its levels name, through their attributes' IDs.
 */
function hierarchies(
  xml: string,
  table: string,
  attributes: ReadonlyMap<string, string>,
): ExcelHierarchyNames[] {
  const block = /<Hierarchies>([\s\S]*?)<\/Hierarchies>/u.exec(xml)?.[1] ?? "";
  const found: ExcelHierarchyNames[] = [];
  for (const [, body = ""] of block.matchAll(/<Hierarchy>([\s\S]*?)<\/Hierarchy>/gu)) {
    const name = /^\s*<Name>([^<]*)<\/Name>/u.exec(body)?.[1];
    const levels = [...body.matchAll(/<SourceAttributeID>([^<]*)<\/SourceAttributeID>/gu)].map(
      (match) => attributes.get(unescape_xml(match[1] ?? "")) ?? unescape_xml(match[1] ?? ""),
    );
    if (name !== undefined && levels.length > 0) {
      found.push({ table, name: unescape_xml(name), levels });
    }
  }
  return found;
}

/** Any other type, such as Binary, counts as text: a pivot can't sum either of them. */
const COLUMN_TYPES: Readonly<Record<string, ModelColumnType>> = {
  BigInt: "wholeNumber",
  Integer: "wholeNumber",
  Double: "decimalNumber",
  Currency: "decimalNumber",
  Date: "date",
  Boolean: "boolean",
};

/** A column of Excel's model, by its name. */
export interface ExcelColumn {
  readonly name: string;
  readonly type: ModelColumnType;
}

/**
 * The columns of each table of the data model in `part`, by table name, or undefined when its
 * table definitions cannot be read. `maxBytes` bounds the definitions' size.
 */
export function readExcelColumns(
  part: Uint8Array,
  maxBytes: number,
): ReadonlyMap<string, readonly ExcelColumn[]> | undefined {
  const dimensions = readBackupFiles(part, (path) => DIMENSION.test(path), maxBytes);
  if (dimensions === undefined) return undefined;
  const tables = new Map<string, ExcelColumn[]>();
  for (const file of dimensions) {
    const xml = DECODER.decode(file);
    const table = /<Dimension>\s*<Name>([^<]*)<\/Name>/u.exec(xml)?.[1];
    if (table === undefined) return undefined;
    const columns: ExcelColumn[] = [];
    for (const [, body = ""] of xml.matchAll(/<Attribute>([\s\S]*?)<\/Attribute>/gu)) {
      const name = /^\s*<Name>([^<]*)<\/Name>/u.exec(body)?.[1];
      const stored = /<DataType>([^<]*)<\/DataType>/u.exec(body)?.[1];
      // The other elements of this name only refer to a column by its ID.
      if (name === undefined || stored === undefined) continue;
      if (/<Type(?: [^>]*)?>RowNumber<\/Type>/u.test(body)) continue;
      const type =
        /<(?:\w+:)?InferredDatatype>([^<]*)<\/(?:\w+:)?InferredDatatype>/u.exec(body)?.[1] ??
        stored;
      columns.push({ name: unescape_xml(name), type: COLUMN_TYPES[type] ?? "text" });
    }
    tables.set(unescape_xml(table), columns);
  }
  return tables;
}

/**
 * The inactive relationships, the date tables, the calculated columns and the hierarchies of the data model in
 * `part`, Excel's `item.data`, or undefined when its table definitions
 * cannot be read. `maxBytes` bounds the definitions' size.
 */
export function readExcelTableDefinitions(
  part: Uint8Array,
  maxBytes: number,
): ExcelTableDefinitions | undefined {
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
  const date_tables: ExcelDateTableNames[] = [];
  const calculated: ExcelMeasure[] = [];
  const user_hierarchies: ExcelHierarchyNames[] = [];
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
    const date_column = date_attribute(xml);
    if (date_column !== undefined) {
      date_tables.push({ table: unescape_xml(head[1] ?? ""), column: date_column });
    }
    calculated.push(...calculated_columns(xml, unescape_xml(head[1] ?? "")));
    user_hierarchies.push(...hierarchies(xml, unescape_xml(head[1] ?? ""), attributes));
    for (const [element] of xml.matchAll(/<(\w+:)?Relationship>[\s\S]*?<\/\1?Relationship>/gu)) {
      const id = /<ID>([^<]*)<\/ID>/u.exec(element)?.[1];
      const from = relationship_end(element, "From");
      const to = relationship_end(element, "To");
      if (id !== undefined && from !== undefined && to !== undefined) {
        relationships.push({ id, from, to });
      }
    }
  }
  const inactive = relationships.flatMap(({ id, from, to }) => {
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
  return {
    inactiveRelationships: inactive,
    dateTables: date_tables,
    calculatedColumns: calculated,
    hierarchies: user_hierarchies,
  };
}
