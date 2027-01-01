/*
 * The columns of the tables of an Excel data model, read from their definitions in
 * `xl/model/item.data` (`<Table>.<n>.dim.xml`), as files saved by Excel 16.0.20625 have them.
 */

import type { OpenExcelModel } from "@sheetwrite/core/codec";

import type { ModelColumnType } from "./model-names.js";

const DIMENSION = /\\[^\\]+\.\d+\.dim\.xml$/iu;
const DECODER = new TextDecoder("utf-8");

function unescape_xml(value: string): string {
  return value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&amp;", "&");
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
 * The columns of each table of the data model in `part`, by table name, or undefined when a
 * table has no name.
 */
export function readExcelColumns(
  part: Pick<OpenExcelModel, "files">,
): ReadonlyMap<string, readonly ExcelColumn[]> | undefined {
  const tables = new Map<string, ExcelColumn[]>();
  for (const { content } of part.files((path) => DIMENSION.test(path))) {
    const xml = DECODER.decode(content);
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
