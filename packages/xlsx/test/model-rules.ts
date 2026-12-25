/**
 * The rules an Excel data model must keep for Excel to load it ([MS-XLSX] 2.1.6, 2.6.128–2.6.132;
 * [MS-XLDM] 2.1): a part that breaks one opens with an empty model, or with "An issue with the
 * Data Model is preventing Microsoft Excel from opening this workbook". Each problem names the
 * part and the rule. Not a schema check: the rules Excel is known to enforce.
 */

import { readExcelTableDefinitions } from "../src/model/relationship-import.js";
import {
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
} from "../src/xml.js";
import { type Files, partRelationships, partXml } from "./table-rules.js";

const WORKBOOK = "xl/workbook.xml";
const POWER_PIVOT_DATA = "/powerPivotData";
const DATA_MODEL_EXTENSION = "{FCE2AD5D-F65C-4FA6-A056-5C36A1767C68}";
const UTF16 = new TextDecoder("utf-16le", { ignoreBOM: true });
/** [MS-XLDM] 2.1: sections start on 4,096-byte pages. */
const PAGE_SIZE = 4096;
const SIGNATURE = "\uFEFFSTREAM_STORAGE_SIGNATURE_)!@#$%^&*(";
const BLOCK_HEADER_SIZE = 4;
const CRC_SIZE = 4;

let crc_table: Uint32Array | undefined;

/** [MS-XLDM] 2.1.2.2.1.1, complemented as Excel stores it. */
function crc_marker(bytes: Uint8Array): number {
  if (!crc_table) {
    crc_table = new Uint32Array(256);
    for (let index = 0; index < 256; index += 1) {
      let value = index << 24;
      for (let bit = 0; bit < 8; bit += 1)
        value = value & 0x80000000 ? (value << 1) ^ 0x04c11db7 : value << 1;
      crc_table[index] = value >>> 0;
    }
  }
  let crc = 0xffffffff;
  for (const byte of bytes)
    crc = ((crc << 8) ^ (crc_table[((crc >>> 24) ^ byte) & 0xff] ?? 0)) >>> 0;
  return ~crc >>> 0;
}

function tag(text: string, name: string): string | undefined {
  return new RegExp(`<${name}>([^<]*)</${name}>`).exec(text)?.[1];
}

/**
 * The container's own rules: the header, every stored file's CRC marker and
 * block framing, and a log whose files the virtual directory holds.
 */
function container_problems(item: Uint8Array): string[] {
  const part = "xl/model/item.data";
  const header = UTF16.decode(item.subarray(0, PAGE_SIZE));
  if (!header.startsWith(SIGNATURE))
    return [`${part}: the header lacks the stream storage signature`];
  const directory_offset = Number(tag(header, "m_cbOffsetHeader"));
  const directory_size = Number(tag(header, "DataSize"));
  if (directory_offset % PAGE_SIZE !== 0 || directory_offset + directory_size > item.length) {
    return [`${part}: the virtual directory lies outside the part or off a page`];
  }
  const directory = UTF16.decode(
    item.subarray(directory_offset, directory_offset + directory_size),
  );
  const problems: string[] = [];
  const stored = new Map<string, Uint8Array>();
  for (const [, entry] of directory.matchAll(/<BackupFile>(.*?)<\/BackupFile>/g)) {
    const name = tag(entry ?? "", "Path") ?? "";
    const offset = Number(tag(entry ?? "", "m_cbOffsetHeader"));
    const size = Number(tag(entry ?? "", "Size"));
    const bytes = item.subarray(offset, offset + size);
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    if (
      bytes.length < CRC_SIZE ||
      view.getUint32(size - CRC_SIZE, true) !== crc_marker(bytes.subarray(0, size - CRC_SIZE))
    ) {
      problems.push(`${part}: stored file ${name} has a wrong CRC marker`);
    }
    stored.set(name, bytes.subarray(0, size - CRC_SIZE));
  }
  if (Number(tag(header, "Files")) !== stored.size)
    problems.push(`${part}: the header counts other files than the directory lists`);
  const log = stored.get("LOG");
  if (!log) return [...problems, `${part}: the backup log is missing`];
  for (const [, entry] of UTF16.decode(log).matchAll(/<BackupFile>(.*?)<\/BackupFile>/g)) {
    const name = tag(entry ?? "", "StoragePath") ?? "";
    const bytes = stored.get(name);
    if (!bytes) {
      problems.push(`${part}: the log names stored file ${name}, which the directory lacks`);
      continue;
    }
    let content = 0;
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    for (let offset = 0; offset < bytes.length;) {
      content += view.getUint16(offset, true);
      offset += BLOCK_HEADER_SIZE + view.getUint16(offset + 2, true);
      if (offset > bytes.length)
        problems.push(`${part}: stored file ${name} has a block past its end`);
    }
    if (content !== Number(tag(entry ?? "", "Size"))) {
      problems.push(
        `${part}: stored file ${name} holds ${content} bytes, the log says ${tag(entry ?? "", "Size")}`,
      );
    }
  }
  return problems;
}

/** The files of a model part that `isWanted` accepts, read by the rules above: this writer compresses none. */
export function modelFiles(
  item: Uint8Array,
  isWanted: (path: string) => boolean,
): { path: string; content: Uint8Array }[] {
  const header = UTF16.decode(item.subarray(0, PAGE_SIZE));
  const directory_offset = Number(tag(header, "m_cbOffsetHeader"));
  const directory = UTF16.decode(
    item.subarray(directory_offset, directory_offset + Number(tag(header, "DataSize"))),
  );
  const stored = new Map(
    [...directory.matchAll(/<BackupFile>(.*?)<\/BackupFile>/g)].map(([, entry = ""]) => {
      const offset = Number(tag(entry, "m_cbOffsetHeader"));
      const end = offset + Number(tag(entry, "Size")) - CRC_SIZE;
      return [tag(entry, "Path"), item.subarray(offset, end)] as const;
    }),
  );
  const log = UTF16.decode(stored.get("LOG"));
  return [...log.matchAll(/<BackupFile>(.*?)<\/BackupFile>/g)].flatMap(([, entry = ""]) => {
    const path = tag(entry, "Path") ?? "";
    const blocks = stored.get(tag(entry, "StoragePath"));
    if (blocks === undefined || !isWanted(path)) return [];
    const view = new DataView(blocks.buffer, blocks.byteOffset, blocks.byteLength);
    const content: number[] = [];
    for (let offset = 0; offset < blocks.length;) {
      const start = offset + BLOCK_HEADER_SIZE;
      offset = start + view.getUint16(offset + 2, true);
      for (const byte of blocks.subarray(start, offset)) content.push(byte);
    }
    return [{ path, content: Uint8Array.from(content) }];
  });
}

/** The first file of a model part whose path `isWanted` accepts. */
export function modelFile(
  item: Uint8Array,
  isWanted: (path: string) => boolean,
): Uint8Array | undefined {
  return modelFiles(item, isWanted)[0]?.content;
}

function data_model(workbook: XmlElement): XmlElement | undefined {
  for (const extension of xmlChildren(xmlChild(workbook, "extLst") ?? workbook, "ext")) {
    if (xmlAttribute(extension, "uri")?.toUpperCase() === DATA_MODEL_EXTENSION)
      return xmlChild(extension, "dataModel");
  }
  return undefined;
}

/**
 * The worksheet table, by lower-case name, that each queryTable part fills,
 * by the queryTable's connection ID: a table a query loads into the model is
 * filled from the model through such a connection.
 */
function query_filled_tables(files: Files): Map<string, string> {
  const filled = new Map<string, string>();
  for (const name of Object.keys(files)) {
    if (!/^xl\/tables\/table\d+\.xml$/.test(name)) continue;
    const table = partXml(files, name);
    const table_name = table && xmlAttribute(table, "name");
    for (const relationship of partRelationships(files, name).values()) {
      if (!relationship.type.endsWith("/queryTable")) continue;
      const query_table = partXml(files, relationship.target);
      const connection = query_table && xmlAttribute(query_table, "connectionId");
      if (connection && table_name) filled.set(connection, table_name.toLowerCase());
    }
  }
  return filled;
}

/** Worksheet tables by lower-case name, with their column names. */
function worksheet_tables(files: Files): Map<string, readonly string[]> {
  const tables = new Map<string, readonly string[]>();
  for (const name of Object.keys(files)) {
    if (!/^xl\/tables\/table\d+\.xml$/.test(name)) continue;
    const table = partXml(files, name);
    const table_name = table && xmlAttribute(table, "name");
    if (!table || !table_name) continue;
    const columns = xmlChildren(xmlChild(table, "tableColumns") ?? table, "tableColumn");
    tables.set(
      table_name.toLowerCase(),
      columns.map((column) => xmlAttribute(column, "name") ?? ""),
    );
  }
  return tables;
}

/** The columns of model table `name` as its table store in the model part lists them. */
function model_table_columns(files: Files, name: string): readonly string[] | undefined {
  const part = files["xl/model/item.data"];
  const store = part && modelFile(part, (path) => path.endsWith(`\\${name}.0.tbl.xml`));
  if (!store) return undefined;
  const columns = new TextDecoder()
    .decode(store)
    .matchAll(/class="XMRawColumn" name="([^"]*)"[^>]*><Properties><Settings[^>]*>(\d+)</gu);
  // The row number and the calculated columns aren't the table's own.
  return [...columns].flatMap(([, column = "", settings]) =>
    column === "__XL_RowNumber" || settings === "3073" ? [] : [column],
  );
}

/**
 * The declarations' rules: each model table loads a worksheet table, or is
 * one its query loads into the model alone, and each relationship joins
 * model columns.
 */
function declaration_problems(files: Files, workbook: XmlElement, model: XmlElement): string[] {
  const problems: string[] = [];
  const connections = partXml(files, "xl/connections.xml");
  const by_name = new Map(
    (connections ? xmlChildren(connections, "connection") : []).map((connection) => [
      xmlAttribute(connection, "name") ?? "",
      connection,
    ]),
  );
  const model_connection = [...by_name.values()].some((connection) =>
    [...xmlDescendants(connection, "connection")].some(
      (extension) => xmlAttribute(extension, "model") === "1",
    ),
  );
  if (!model_connection) problems.push("xl/connections.xml: no connection loads the data model");
  const names = new Map(
    xmlChildren(xmlChild(workbook, "definedNames") ?? workbook, "definedName").map((name) => [
      xmlAttribute(name, "name") ?? "",
      name.text,
    ]),
  );
  const tables = worksheet_tables(files);
  const filled = query_filled_tables(files);
  const columns = new Map<string, readonly string[]>();
  for (const table of xmlChildren(xmlChild(model, "modelTables") ?? model, "modelTable")) {
    const name = xmlAttribute(table, "name") ?? "";
    const connection = by_name.get(xmlAttribute(table, "connection") ?? "");
    const range = connection && [...xmlDescendants(connection, "rangePr")][0];
    const source = range && xmlAttribute(range, "sourceName");
    // A table a query loads (a type 100 connection naming a data source) is the worksheet table
    // the model fills through a connection to that model table.
    const filling =
      connection && xmlAttribute(connection, "type") === "100"
        ? [...by_name.values()].find((candidate) => {
            const database = xmlChild(candidate, "dbPr");
            return (
              database !== undefined &&
              xmlAttribute(database, "commandType") === "3" &&
              xmlAttribute(database, "command") === name
            );
          })
        : undefined;
    const target =
      source !== undefined
        ? /^(.+)\[\]$/.exec(names.get(source) ?? source)?.[1]
        : filling && filled.get(xmlAttribute(filling, "id") ?? "");
    // A table its query loads into the model alone fills no worksheet table; its columns are
    // the model's own.
    const model_only = connection && xmlAttribute(connection, "type") === "100" && !filling;
    const worksheet = model_only
      ? model_table_columns(files, name)
      : target === undefined
        ? undefined
        : tables.get(target.toLowerCase());
    if (worksheet === undefined) {
      problems.push(
        `${WORKBOOK}: model table ${name} does not load a worksheet table through its connection`,
      );
      continue;
    }
    columns.set(name, worksheet);
  }
  // A calculated column is a model column that only the model part holds.
  const part = files["xl/model/item.data"];
  const definitions =
    part && readExcelTableDefinitions({ files: (isWanted) => modelFiles(part, isWanted) });
  for (const calculated of definitions ? definitions.calculatedColumns : []) {
    columns.set(calculated.table, [...(columns.get(calculated.table) ?? []), calculated.name]);
  }
  for (const relationship of xmlChildren(
    xmlChild(model, "modelRelationships") ?? model,
    "modelRelationship",
  )) {
    for (const side of ["from", "to"]) {
      const table = xmlAttribute(relationship, `${side}Table`) ?? "";
      const column = xmlAttribute(relationship, `${side}Column`) ?? "";
      if (!columns.get(table)?.includes(column)) {
        problems.push(
          `${WORKBOOK}: a model relationship names ${table}[${column}], which is not a model column`,
        );
      }
    }
  }
  return [...problems, ...olap_pivot_problems(files, by_name, columns)];
}

/**
 * Pivots over the data model ([MS-XLSX] 2.6.124, 2.6.128): an external cache
 * names a connection that exists, its hierarchies name model columns, and
 * its table lists one pivot hierarchy for each cache hierarchy.
 */
function olap_pivot_problems(
  files: Files,
  connections: ReadonlyMap<string, XmlElement>,
  columns: ReadonlyMap<string, readonly string[]>,
): string[] {
  const problems: string[] = [];
  const ids = new Set(
    [...connections.values()].map((connection) => xmlAttribute(connection, "id")),
  );
  const hierarchy_counts = new Map<string, number>();
  for (const name of Object.keys(files)) {
    if (!/^xl\/pivotCache\/pivotCacheDefinition\d+\.xml$/u.test(name)) continue;
    const cache = partXml(files, name);
    const source = cache && xmlChild(cache, "cacheSource");
    if (!cache || xmlAttribute(source ?? cache, "type") !== "external") continue;
    if (!ids.has(xmlAttribute(source ?? cache, "connectionId"))) {
      problems.push(`${name}: the cache names a connection that does not exist`);
    }
    const hierarchies = xmlChildren(xmlChild(cache, "cacheHierarchies") ?? cache, "cacheHierarchy");
    hierarchy_counts.set(name, hierarchies.length);
    for (const hierarchy of hierarchies) {
      const unique = xmlAttribute(hierarchy, "uniqueName") ?? "";
      const column = /^\[(.+)\]\.\[(.+)\]$/u.exec(unique);
      if (!column || column[1] === "Measures") continue;
      if (!columns.get(column[1] ?? "")?.includes(column[2] ?? "")) {
        problems.push(`${name}: hierarchy ${unique} is not a model column`);
      }
    }
  }
  for (const name of Object.keys(files)) {
    if (!/^xl\/pivotTables\/pivotTable\d+\.xml$/u.test(name)) continue;
    const table = partXml(files, name);
    const cache = [...partRelationships(files, name).values()][0]?.target;
    const expected = cache === undefined ? undefined : hierarchy_counts.get(cache);
    if (!table || expected === undefined) continue;
    const listed = xmlChildren(xmlChild(table, "pivotHierarchies") ?? table, "pivotHierarchy");
    if (listed.length !== expected) {
      problems.push(
        `${name}: the table lists ${listed.length} pivot hierarchies for ${expected} cache hierarchies`,
      );
    }
  }
  return problems;
}

/** Data model problems of an unzipped package: none when it has no data model. */
export function dataModelProblems(files: Files): string[] {
  const workbook = partXml(files, WORKBOOK);
  if (!workbook) return [];
  const model_part = [...partRelationships(files, WORKBOOK).values()].find((relationship) =>
    relationship.type.endsWith(POWER_PIVOT_DATA),
  );
  const model = data_model(workbook);
  if (!model_part && !model) return [];
  if (!model_part || !model)
    return [`${WORKBOOK}: the data model part and its declaration must come together`];
  const item = files[model_part.target];
  if (!item) return [`${WORKBOOK}: the data model part ${model_part.target} is missing`];
  return [...container_problems(item), ...declaration_problems(files, workbook, model)];
}
