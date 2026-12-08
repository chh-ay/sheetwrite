/**
 * A small reader for the parts of an XLSX file the Excel checks compare:
 * cell values and formulas, tables, charts, external links and the
 * workbook's data model relationships. It reads what the file says, without
 * Sheetwrite's import, so it shows exactly what Excel saved.
 */
import { inflateRawSync } from "node:zlib";

/** One XML element, with its namespace prefix dropped from its name. */
export interface XmlNode {
  readonly name: string;
  readonly attributes: Readonly<Record<string, string>>;
  readonly children: XmlNode[];
  text: string;
}

const ENTITIES: Readonly<Record<string, string>> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
};
const DECIMAL = 10;
const HEXADECIMAL = 16;

function unescape_xml(text: string): string {
  return text.replace(/&(#x[0-9a-fA-F]+|#\d+|\w+);/g, (entity: string, name: string) => {
    if (name.startsWith("#x"))
      return String.fromCodePoint(Number.parseInt(name.slice(2), HEXADECIMAL));
    if (name.startsWith("#")) return String.fromCodePoint(Number.parseInt(name.slice(1), DECIMAL));
    return ENTITIES[name] ?? entity;
  });
}

const local_name = (name: string) => name.slice(name.indexOf(":") + 1);

/** Parse XML into elements; declarations, comments and processing instructions are skipped. */
export function parseXml(xml: string): XmlNode {
  const root: XmlNode = { name: "#document", attributes: {}, children: [], text: "" };
  const open: XmlNode[] = [root];
  const token =
    /<\?[\s\S]*?\?>|<!--[\s\S]*?-->|<!\[CDATA\[([\s\S]*?)\]\]>|<(\/?)([^\s/>]+)([^>]*?)(\/?)>|([^<]+)/g;
  for (const match of xml.matchAll(token)) {
    const [, cdata, closing, name, attribute_text, self_closing, text] = match;
    const parent = open[open.length - 1];
    if (!parent) throw new Error("XML closes more elements than it opens");
    if (cdata !== undefined) parent.text += cdata;
    else if (text !== undefined) parent.text += unescape_xml(text);
    else if (name === undefined) continue;
    else if (closing) open.pop();
    else {
      const attributes: Record<string, string> = {};
      for (const [, key, value] of (attribute_text ?? "").matchAll(/([^\s=]+)\s*=\s*"([^"]*)"/g)) {
        if (key !== undefined && value !== undefined)
          attributes[local_name(key)] = unescape_xml(value);
      }
      const element: XmlNode = { name: local_name(name), attributes, children: [], text: "" };
      parent.children.push(element);
      if (!self_closing) open.push(element);
    }
  }
  return root;
}

export const childrenOf = (node: XmlNode | undefined, name: string) =>
  node?.children.filter((child) => child.name === name) ?? [];
export const childOf = (node: XmlNode | undefined, name: string) =>
  node?.children.find((child) => child.name === name);

/** Every element named `name` under `node`, in document order. */
export function descendants(node: XmlNode | undefined, name: string): XmlNode[] {
  if (!node) return [];
  return node.children.flatMap((child) => [
    ...(child.name === name ? [child] : []),
    ...descendants(child, name),
  ]);
}

/** The text of an element and everything under it, as Excel's rich text runs join. */
export function textOf(node: XmlNode | undefined): string {
  if (!node) return "";
  return node.text + node.children.map(textOf).join("");
}

/** A cell as the file holds it: its value as text, its type and its formula. */
export interface FileCell {
  readonly value: string;
  /** SpreadsheetML cell type: `s`, `str`, `inlineStr`, `b`, `e` or `n`. */
  readonly type: string;
  readonly formula?: string;
  /** The range a dynamic-array or array formula covers, such as `D4:D6`. */
  readonly arrayRef?: string;
}

interface Relationship {
  readonly target: string;
  readonly type: string;
  readonly external: boolean;
}

function join_path(base: string, target: string): string {
  if (target.startsWith("/")) return target.slice(1);
  const parts = base.split("/").slice(0, -1);
  for (const part of target.split("/")) {
    if (part === "..") parts.pop();
    else if (part !== ".") parts.push(part);
  }
  return parts.join("/");
}

// ZIP layout (APPNOTE.TXT 4.3): the end of central directory record points to
// the central directory, whose headers point to each entry's local header.
const END_OF_CENTRAL_DIRECTORY = 0x06054b50;
const CENTRAL_HEADER = 0x02014b50;
const END_RECORD_SIZE = 22;
const CENTRAL_HEADER_SIZE = 46;
const LOCAL_HEADER_SIZE = 30;
const MAX_COMMENT = 0xffff;
const STORED = 0;
const DEFLATED = 8;
const DOS_YEAR_BASE = 1980;
/** 1980-01-01, the first DOS date; writers that keep no times store it for every entry. */
const DOS_FIRST_DATE = 0x21;

/**
 * A DOS date and time (APPNOTE.TXT 4.4.6) in milliseconds since 1970. The
 * fields carry no time zone, so they are read as UTC. The first DOS date with
 * no time, or no date at all, means the writer kept no time.
 */
function dos_time(date: number, time: number): number | undefined {
  if (date === 0 || (date === DOS_FIRST_DATE && time === 0)) return undefined;
  // Date: year since 1980 in bits 9-15, month in 5-8, day in 0-4.
  // Time: hour in bits 11-15, minute in 5-10, seconds / 2 in 0-4.
  return Date.UTC(
    DOS_YEAR_BASE + (date >> 9),
    ((date >> 5) & 0xf) - 1,
    date & 0x1f,
    time >> 11,
    (time >> 5) & 0x3f,
    (time & 0x1f) * 2,
  );
}

/**
 * The entries of a ZIP file by path, and the newest entry time it records.
 * XLSX files need neither ZIP64 nor encryption.
 */
function unzip(bytes: Uint8Array): { entries: Map<string, Uint8Array>; newest?: number } {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let end = bytes.byteLength - END_RECORD_SIZE;
  const lowest = Math.max(0, end - MAX_COMMENT);
  while (end >= lowest && view.getUint32(end, true) !== END_OF_CENTRAL_DIRECTORY) end--;
  if (end < lowest) throw new Error("Not a ZIP file: no end of central directory record");
  const count = view.getUint16(end + 10, true);
  let offset = view.getUint32(end + 16, true);
  const names = new TextDecoder();
  const entries = new Map<string, Uint8Array>();
  let newest: number | undefined;
  for (let index = 0; index < count; index++) {
    if (view.getUint32(offset, true) !== CENTRAL_HEADER)
      throw new Error("Broken ZIP central directory");
    const method = view.getUint16(offset + 10, true);
    const modified = dos_time(view.getUint16(offset + 14, true), view.getUint16(offset + 12, true));
    if (modified !== undefined && (newest === undefined || modified > newest)) newest = modified;
    const compressed_size = view.getUint32(offset + 20, true);
    const name_length = view.getUint16(offset + 28, true);
    const extra_length = view.getUint16(offset + 30, true);
    const comment_length = view.getUint16(offset + 32, true);
    const local = view.getUint32(offset + 42, true);
    const name = names.decode(
      bytes.subarray(offset + CENTRAL_HEADER_SIZE, offset + CENTRAL_HEADER_SIZE + name_length),
    );
    const data_start =
      local +
      LOCAL_HEADER_SIZE +
      view.getUint16(local + 26, true) +
      view.getUint16(local + 28, true);
    const data = bytes.subarray(data_start, data_start + compressed_size);
    if (method === STORED) entries.set(name, data);
    else if (method === DEFLATED) entries.set(name, new Uint8Array(inflateRawSync(data)));
    else throw new Error(`ZIP entry ${name} uses compression method ${method}`);
    offset += CENTRAL_HEADER_SIZE + name_length + extra_length + comment_length;
  }
  return newest === undefined ? { entries } : { entries, newest };
}

/** The metadata type whose value metadata blocks name rich values. */
const RICH_VALUE_TYPE = "XLRICHVALUE";
/** The error of each `errorType` Excel writes as a rich value. */
const RICH_ERROR_TYPES: Readonly<Record<string, string>> = {
  "8": "#SPILL!",
  "13": "#CALC!",
};

/** An XLSX package, read once. */
export class XlsxPackage {
  private readonly files: Map<string, Uint8Array>;
  private shared_strings: string[] | undefined;
  private sheet_paths: Map<string, string> | undefined;
  private read_rich_errors: readonly (string | undefined)[] | undefined;
  /** The newest time the ZIP entries record, in milliseconds since 1970, read as UTC. */
  readonly newestEntryTime: number | undefined;

  constructor(bytes: Uint8Array) {
    const { entries, newest } = unzip(bytes);
    this.files = entries;
    this.newestEntryTime = newest;
  }

  get paths(): string[] {
    return [...this.files.keys()];
  }

  text(path: string): string | undefined {
    const file = this.files.get(path);
    return file ? new TextDecoder().decode(file) : undefined;
  }

  xml(path: string): XmlNode | undefined {
    const text = this.text(path);
    return text === undefined ? undefined : parseXml(text);
  }

  /** The relationships of `path`, by ID, with targets resolved to package paths. */
  relationships(path: string): Map<string, Relationship> {
    const slash = path.lastIndexOf("/");
    const rels_path = `${path.slice(0, slash + 1)}_rels/${path.slice(slash + 1)}.rels`;
    const map = new Map<string, Relationship>();
    for (const rel of descendants(this.xml(rels_path), "Relationship")) {
      const { Id: id, Target: target = "", Type: type = "", TargetMode: mode } = rel.attributes;
      if (id === undefined) continue;
      const external = mode === "External";
      map.set(id, { target: external ? target : join_path(path, target), type, external });
    }
    return map;
  }

  /** Parts that `path` relates to with a relationship type ending in `/kind`. */
  related(path: string, kind: string): Relationship[] {
    return [...this.relationships(path).values()].filter((rel) => rel.type.endsWith(`/${kind}`));
  }

  /** Worksheet part of the sheet named `name`. */
  sheetPath(name: string): string | undefined {
    // Read the workbook's sheet list once: a capture workbook has one sheet per check.
    if (this.sheet_paths === undefined) {
      const rels = this.relationships("xl/workbook.xml");
      this.sheet_paths = new Map();
      for (const sheet of descendants(this.xml("xl/workbook.xml"), "sheet")) {
        const { name: sheet_name, id } = sheet.attributes;
        const target = id === undefined ? undefined : rels.get(id)?.target;
        if (sheet_name !== undefined && target !== undefined && !this.sheet_paths.has(sheet_name)) {
          this.sheet_paths.set(sheet_name, target);
        }
      }
    }
    return this.sheet_paths.get(name);
  }

  private strings(): string[] {
    // A string item is one <t>, or rich text runs <r><t>; phonetic runs <rPh> are not shown.
    this.shared_strings ??= childrenOf(childOf(this.xml("xl/sharedStrings.xml"), "sst"), "si").map(
      (item) =>
        item.children
          .map((part) =>
            part.name === "t"
              ? part.text
              : part.name === "r"
                ? (childOf(part, "t")?.text ?? "")
                : "",
          )
          .join(""),
    );
    return this.shared_strings;
  }

  /**
   * The newer error each value metadata block names, by block (a cell's `vm`
   * less 1). Excel saves `#SPILL!` and `#CALC!` as `#VALUE!` in `<v>`, with
   * `vm` naming a rich value whose `_error` structure gives the error type
   * ([MS-XLSX] 2.3.6); undefined for a block that names another value.
   */
  private rich_errors(): readonly (string | undefined)[] {
    if (this.read_rich_errors !== undefined) return this.read_rich_errors;
    const metadata = childOf(this.xml("xl/metadata.xml"), "metadata");
    const type_names = childrenOf(childOf(metadata, "metadataTypes"), "metadataType").map(
      (type) => type.attributes.name,
    );
    const future = childrenOf(metadata, "futureMetadata").find(
      (block) => block.attributes.name === RICH_VALUE_TYPE,
    );
    const value_indexes = childrenOf(future, "bk").map(
      (block) => descendants(block, "rvb")[0]?.attributes.i,
    );
    const structures = childOf(this.xml("xl/richData/rdrichvaluestructure.xml"), "rvStructures");
    const error_type_positions = childrenOf(structures, "s").map((structure) =>
      structure.attributes.t === "_error"
        ? childrenOf(structure, "k").findIndex((key) => key.attributes.n === "errorType")
        : -1,
    );
    const values = childrenOf(childOf(this.xml("xl/richData/rdrichvalue.xml"), "rvData"), "rv");
    const errors = values.map((value) => {
      const position = error_type_positions[Number(value.attributes.s)] ?? -1;
      const error_type = position < 0 ? undefined : childrenOf(value, "v")[position]?.text;
      return error_type === undefined ? undefined : RICH_ERROR_TYPES[error_type];
    });
    this.read_rich_errors = childrenOf(childOf(metadata, "valueMetadata"), "bk").map((block) => {
      const record = childrenOf(block, "rc").find(
        (candidate) => type_names[Number(candidate.attributes.t) - 1] === RICH_VALUE_TYPE,
      );
      const index = record === undefined ? undefined : value_indexes[Number(record.attributes.v)];
      return index === undefined ? undefined : errors[Number(index)];
    });
    return this.read_rich_errors;
  }

  /** The cells of sheet `name` by A1 reference. */
  cells(name: string): Map<string, FileCell> {
    const path = this.sheetPath(name);
    const cells = new Map<string, FileCell>();
    if (!path) return cells;
    for (const cell of descendants(this.xml(path), "c")) {
      const ref = cell.attributes.r;
      if (ref === undefined) continue;
      const type = cell.attributes.t ?? "n";
      const raw = childOf(cell, "v")?.text ?? "";
      const value =
        type === "s"
          ? (this.strings()[Number(raw)] ?? "")
          : type === "inlineStr"
            ? descendants(childOf(cell, "is"), "t")
                .map((run) => run.text)
                .join("")
            : type === "b"
              ? raw === "1"
                ? "TRUE"
                : "FALSE"
              : type === "e" && cell.attributes.vm !== undefined
                ? (this.rich_errors()[Number(cell.attributes.vm) - 1] ?? raw)
                : raw;
      const formula_element = childOf(cell, "f");
      const formula = formula_element?.text;
      const array_ref =
        formula_element?.attributes.t === "array" ? formula_element.attributes.ref : undefined;
      cells.set(ref, {
        value,
        type,
        ...(formula ? { formula } : {}),
        ...(array_ref ? { arrayRef: array_ref } : {}),
      });
    }
    return cells;
  }

  /** Table parts of sheet `name`. */
  tables(name: string): XmlNode[] {
    const path = this.sheetPath(name);
    if (!path) return [];
    return this.related(path, "table").flatMap((rel) => childrenOf(this.xml(rel.target), "table"));
  }

  /** Chart parts drawn on sheet `name`, in drawing order. */
  charts(name: string): { path: string; chartSpace: XmlNode | undefined }[] {
    const path = this.sheetPath(name);
    if (!path) return [];
    return this.related(path, "drawing").flatMap((drawing) =>
      this.related(drawing.target, "chart").map((chart) => ({
        path: chart.target,
        chartSpace: childOf(this.xml(chart.target), "chartSpace"),
      })),
    );
  }

  /** Relationship types from sheet `name`, such as `pivotTable`. */
  sheetRelationshipKinds(name: string): string[] {
    const path = this.sheetPath(name);
    if (!path) return [];
    return [...this.relationships(path).values()].map((rel) =>
      rel.type.slice(rel.type.lastIndexOf("/") + 1),
    );
  }
}
