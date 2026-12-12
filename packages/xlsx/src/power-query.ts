import type {
  SavedQuery,
  WorkbookSnapshot,
  WorkbookTable,
  XlsxUnsupportedQuery,
} from "@sheetwrite/core";
import { validateWorkbookSnapshot } from "@sheetwrite/core/codec";
import { unzipSync, zipSync } from "fflate";

import { CONTENT_TYPES_NS, MAIN_NS, PACKAGE_RELATIONSHIPS_NS, RELATIONSHIPS_NS } from "./format.js";
import { type OpcPackage, relationshipTypeMatches } from "./opc.js";
import { retainedPartBytes } from "./preservation.js";
import { type QueryConnection, queryConnectionXml } from "./query-connection.js";
import { queriesDigest, queryWarning, textDigest } from "./query-digest.js";
import type { QueryTableBinding } from "./query-table.js";
import type { XlsxCodecContext } from "./resources.js";
import type { WorkbookWriteHook } from "./writer.js";
import { escapeXml, parseXml, xmlAttribute, xmlChild, xmlChildren } from "./xml.js";
import type { ZipPart } from "./zip.js";

/*
 * Power Query parts ([MS-QDEFF], https://learn.microsoft.com/openspecs/office_file_formats/ms-qdeff/):
 * a customXml item holds `<DataMashup>` with a base64 binary stream (2.2) of
 * length-prefixed Package Parts (an OPC package with Formulas/Section1.m),
 * Permissions, Metadata and Permission Bindings. Output tables bind to their
 * query through `xl/connections.xml` and a queryTable part (ECMA-376 Part 1,
 * 18.13 and 18.12). M text comes only from the Power Query codec, and import
 * reads it as text: nothing in a workbook is evaluated or fetched.
 */

const DATA_MASHUP_NS = "http://schemas.microsoft.com/DataMashup";
const CUSTOM_XML_PROPS_NS = "http://schemas.openxmlformats.org/officeDocument/2006/customXml";
const CUSTOM_XML_REL = `${RELATIONSHIPS_NS}/customXml`;
const CUSTOM_XML_PROPS_REL = `${RELATIONSHIPS_NS}/customXmlProps`;
const CONNECTIONS_REL = `${RELATIONSHIPS_NS}/connections`;
const CUSTOM_XML_PROPS_CONTENT =
  "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
const CONNECTIONS_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.connections+xml";
const XML_CONTENT = "application/xml";
const RELATIONSHIPS_CONTENT = "application/vnd.openxmlformats-package.relationships+xml";

/** Metadata entry that records which Section1.m text Sheetwrite wrote with the hidden workbook metadata. */
const SECTION_DIGEST_ENTRY = "SheetwriteSectionDigest";

const UINT32_BYTES = 4;
const BINARY_VERSION = 0;
// Caps on the unsupported query members the snapshot keeps. They match the
// snapshot protocol caps (core document-protocol.ts).
const MAX_UNSUPPORTED_QUERIES = 256;
const MAX_QUERY_MEMBER_LENGTH = 1024;
const MAX_QUERY_REASON_LENGTH = 64;
/** Bounds the decoded mashup; a workbook's queries are small text. */
const MAX_MASHUP_BYTES = 16 * 1024 * 1024;
const MAX_SECTION_BYTES = 4 * 1024 * 1024;
const UTF16_LE_BOM = [0xff, 0xfe] as const;
const UTF16_BE_BOM = [0xfe, 0xff] as const;

const utf8 = new TextEncoder();
const utf8_decoder = new TextDecoder("utf-8", { fatal: true });

// --- Reading -----------------------------------------------------------------

/** Per-query metadata from the mashup's Metadata XML ([MS-QDEFF] 2.5.1). */
interface MemberMetadata {
  readonly fillEnabled: boolean;
  readonly fillTarget?: string;
}

interface Mashup {
  readonly section: string;
  readonly members: ReadonlyMap<string, MemberMetadata>;
  readonly digest?: string;
}

function starts_with(bytes: Uint8Array, prefix: readonly number[]): boolean {
  return prefix.every((byte, index) => bytes[index] === byte);
}

/** Excel writes the item as UTF-16; the XML reader takes UTF-8 without a declaration. */
function item_xml(bytes: Uint8Array): Uint8Array {
  let text: string;
  if (starts_with(bytes, UTF16_LE_BOM))
    text = new TextDecoder("utf-16le").decode(bytes.subarray(2));
  else if (starts_with(bytes, UTF16_BE_BOM))
    text = new TextDecoder("utf-16be").decode(bytes.subarray(2));
  else return bytes;

  return utf8.encode(text.replace(/^<\?xml[^>]*\?>/u, ""));
}

function uint32(view: DataView, offset: number): number {
  if (offset + UINT32_BYTES > view.byteLength) throw new RangeError("Truncated DataMashup stream");

  return view.getUint32(offset, true);
}

/** The four length-prefixed streams after the version ([MS-QDEFF] 2.2). */
function streams(binary: Uint8Array): Uint8Array[] {
  const view = new DataView(binary.buffer, binary.byteOffset, binary.byteLength);
  if (uint32(view, 0) !== BINARY_VERSION) throw new RangeError("Unsupported DataMashup version");

  const output: Uint8Array[] = [];
  let offset = UINT32_BYTES;
  for (let index = 0; index < 4; index++) {
    const length = uint32(view, offset);
    offset += UINT32_BYTES;
    if (offset + length > binary.byteLength) throw new RangeError("Truncated DataMashup stream");

    output.push(binary.subarray(offset, offset + length));
    offset += length;
  }

  return output;
}

function decode_base64(text: string): Uint8Array {
  const compact = text.replace(/\s+/gu, "");
  if ((compact.length * 3) / 4 > MAX_MASHUP_BYTES) throw new RangeError("DataMashup is too large");

  const binary = atob(compact);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
  return bytes;
}

function strip_bom(text: string): string {
  return text.startsWith("\uFEFF") ? text.slice(1) : text;
}

function read_metadata(
  stream: Uint8Array,
  context: XlsxCodecContext,
): { members: Map<string, MemberMetadata>; digest?: string } {
  const members = new Map<string, MemberMetadata>();
  const view = new DataView(stream.buffer, stream.byteOffset, stream.byteLength);
  const length = uint32(view, UINT32_BYTES);
  const xml = stream.subarray(2 * UINT32_BYTES, 2 * UINT32_BYTES + length);
  const root = parseXml(
    utf8.encode(strip_bom(utf8_decoder.decode(xml))),
    "DataMashup metadata",
    context,
  );
  let digest: string | undefined;

  for (const item of xmlChildren(xmlChild(root, "Items") ?? root, "Item")) {
    const location = xmlChild(item, "ItemLocation");
    const type = location ? xmlChild(location, "ItemType")?.text : undefined;
    const path = location ? (xmlChild(location, "ItemPath")?.text ?? "") : "";
    const entries = new Map<string, string>();
    for (const entry of xmlChildren(xmlChild(item, "StableEntries") ?? item, "Entry")) {
      const name = xmlAttribute(entry, "Type");
      const value = xmlAttribute(entry, "Value");
      if (name !== undefined && value !== undefined) entries.set(name, value);
    }

    if (type === "AllFormulas") {
      const recorded = entries.get(SECTION_DIGEST_ENTRY);
      if (recorded?.startsWith("s")) digest = recorded.slice(1);
      continue;
    }

    // Only query items `Section1/<name>` describe a query; step items have a longer path.
    const parts = path.split("/");
    if (type !== "Formula" || parts.length !== 2 || parts[0] !== "Section1") continue;

    const target = entries.get("FillTarget");
    members.set(parts[1] ?? "", {
      fillEnabled: entries.get("FillEnabled") === "l1",
      ...(target?.startsWith("s") ? { fillTarget: target.slice(1) } : {}),
    });
  }

  return { members, ...(digest ? { digest } : {}) };
}

function parse_mashup(
  item: Uint8Array,
  part: string,
  context: XlsxCodecContext,
): Mashup | undefined {
  const root = parseXml(item_xml(item), part, context);
  if (root.name.split(":").pop() !== "DataMashup") return undefined;

  const [package_parts, , metadata] = streams(decode_base64(root.text));
  if (!package_parts || !metadata) throw new RangeError("Truncated DataMashup stream");

  let too_large = false;
  const files = unzipSync(package_parts, {
    filter: (file) => {
      if (file.name !== "Formulas/Section1.m") return false;
      too_large = file.originalSize > MAX_SECTION_BYTES;
      return !too_large;
    },
  });
  const section_bytes = files["Formulas/Section1.m"];
  if (too_large || !section_bytes) throw new RangeError("DataMashup has no readable Section1.m");

  return {
    section: strip_bom(utf8_decoder.decode(section_bytes)),
    ...read_metadata(metadata, context),
  };
}

function workbook_tables(
  snapshot: WorkbookSnapshot,
): Array<{ sheet: string; table: WorkbookTable }> {
  return snapshot.sheets.flatMap((sheet) =>
    (sheet.tables ?? []).map((table) => ({ sheet: sheet.id, table })),
  );
}

/** Imported queries must pass the same admission as saved ones; others are reported, not saved. */
function admissible(snapshot: WorkbookSnapshot, queries: SavedQuery[]): boolean {
  const probe: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: snapshot.workbook.activeSheet, queries },
    sheets: [],
  };
  const result = validateWorkbookSnapshot(probe);

  return result.ok || result.errors.every((error) => !error.path.startsWith("workbook.queries"));
}

/**
 * Reads Power Query parts after the retained graphs are captured. Queries come
 * from the hidden Sheetwrite metadata when it was written with this exact
 * Section1.m, else from the codec; the mashup and connection graphs are tagged
 * with the resulting query digest.
 */
export async function readPowerQuery(
  packageFile: OpcPackage,
  snapshot: WorkbookSnapshot,
  sidecarQueries: readonly SavedQuery[] | undefined,
  context: XlsxCodecContext,
): Promise<void> {
  // The same two sources as `has_custom_xml` in reader.ts.
  const relationships = [
    ...packageFile.relationships(packageFile.officeDocumentPart()),
    ...packageFile.relationships(""),
  ];
  let mashup: Mashup | undefined;
  let mashup_part: string | undefined;

  for (const relationship of relationships) {
    if (relationship.external || !relationshipTypeMatches(relationship.type, "customXml")) continue;

    try {
      const parsed = parse_mashup(
        await packageFile.readBytes(relationship.target),
        relationship.target,
        context,
      );
      if (parsed) {
        mashup = parsed;
        mashup_part = relationship.target;
        break;
      }
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      queryWarning(
        context,
        `Power Query definitions in ${relationship.target} could not be read`,
        relationship.target,
      );
    }
  }

  if (!mashup || !mashup_part) {
    // Without M parts, the hidden Sheetwrite metadata is the only copy of the definitions.
    if (sidecarQueries?.length && admissible(snapshot, [...sidecarQueries])) {
      snapshot.workbook.queries = structuredClone([...sidecarQueries]);
    }
    return;
  }

  let queries: SavedQuery[] | undefined;
  let unsupported: XlsxUnsupportedQuery[] = [];
  if (sidecarQueries?.length && mashup.digest === textDigest(mashup.section)) {
    queries = structuredClone([...sidecarQueries]);
  } else if (context.options?.powerQuery) {
    try {
      const imported = context.options.powerQuery.decode(mashup.section);
      const tables = workbook_tables(snapshot);
      queries = imported.queries.map((query) => {
        const metadata = mashup.members.get(query.name);
        const bound = metadata?.fillEnabled
          ? tables.find((entry) => entry.table.name === metadata.fillTarget)
          : undefined;
        if (!bound) return query;

        return {
          ...query,
          output: {
            table: bound.table.id,
            tableName: bound.table.name,
            anchor: {
              sheet: bound.sheet,
              row: bound.table.range.start.row,
              col: bound.table.range.start.col,
            },
          },
        };
      });

      // The query panel lists these from the kept graph; the caps match the snapshot protocol.
      unsupported = imported.unsupported
        .filter((member) => member.member.length <= MAX_QUERY_MEMBER_LENGTH)
        .slice(0, MAX_UNSUPPORTED_QUERIES)
        .map((member) => ({
          member: member.member,
          reason: member.reason.slice(0, MAX_QUERY_REASON_LENGTH),
        }));
      for (const member of imported.unsupported) {
        queryWarning(
          context,
          `Power Query member ${member.member} was kept as M text and does not refresh in Sheetwrite (${member.reason}${member.detail ? `: ${member.detail}` : ""})`,
          mashup_part,
        );
      }
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      queryWarning(
        context,
        `Power Query section in ${mashup_part} is not a supported M document`,
        mashup_part,
      );
    }
  }

  if (queries?.length) {
    if (admissible(snapshot, queries)) snapshot.workbook.queries = queries;
    else
      queryWarning(
        context,
        "Imported Power Query definitions conflict with each other and were not saved",
        mashup_part,
      );
  }

  // Retained query parts are written back only while the saved queries are unchanged.
  const digest = queriesDigest(snapshot.workbook.queries);
  const source = snapshot.workbook.xlsxSource;
  if (!source) return;

  snapshot.workbook.xlsxSource = {
    ...source,
    graphs: source.graphs.map((graph) =>
      graph.target === mashup_part
        ? {
            ...graph,
            queries: digest,
            ...(unsupported.length > 0 ? { unsupportedQueries: unsupported } : {}),
          }
        : relationshipTypeMatches(graph.type, "connections")
          ? { ...graph, queries: digest }
          : graph,
    ),
  };
}

// --- Writing -----------------------------------------------------------------

function uint32_bytes(value: number): Uint8Array {
  const bytes = new Uint8Array(UINT32_BYTES);
  new DataView(bytes.buffer).setUint32(0, value, true);
  return bytes;
}

function concat(parts: readonly Uint8Array[]): Uint8Array {
  const output = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    output.set(part, offset);
    offset += part.length;
  }
  return output;
}

function length_prefixed(stream: Uint8Array): Uint8Array {
  return concat([uint32_bytes(stream.length), stream]);
}

function encode_base64(bytes: Uint8Array): string {
  const chunk = 0x8000;
  const pieces: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    pieces.push(String.fromCharCode(...bytes.subarray(offset, offset + chunk)));
  }
  return btoa(pieces.join(""));
}

/** The table a query fills, as its metadata describes it. */
interface TableFill {
  readonly table: string;
  readonly columns: readonly string[];
  /** Data rows, without the header and totals rows. */
  readonly rows: number;
}

interface MemberEntry {
  readonly member: string;
  readonly fill?: TableFill;
  /** Whether the data model loads the table the query fills. */
  readonly inModel: boolean;
}

function table_fill(table: WorkbookTable): TableFill {
  const span = table.range.end.row - table.range.start.row + 1;
  return {
    table: table.name,
    columns: table.columns.map((column) => column.name),
    rows: span - (table.headerRow ? 1 : 0) - (table.totalsRow ? 1 : 0),
  };
}

/** A GUID made from `text`, so the same query gets the same `QueryID` in every export. */
function stable_guid(text: string): string {
  const hex = textDigest(text) + textDigest(`${text}\u0000QueryID`);
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20, 32)}`;
}

function metadata_entry(type: string, value: string): string {
  return `<Entry Type="${escapeXml(type)}" Value="${escapeXml(value)}"/>`;
}

/**
 * The entries Excel writes for a query loaded to a table, as type and value: `FillObjectType`
 * Table and `FillTarget` bind the worksheet's query table to the query, and the column names,
 * their identities and the row count describe the result the table holds.
 * `FillToDataModelEnabled` says whether the data model loads the table too.
 */
function table_fill_values(
  member: string,
  fill: TableFill,
  in_model: boolean,
): [type: string, value: string][] {
  const identities = fill.columns.map(
    (column, index) => `Section1/${member}/AutoRemovedColumns1.{${column},${index}}`,
  );
  const relationships = {
    columnCount: fill.columns.length,
    keyColumnNames: [],
    queryRelationships: [],
    columnIdentities: identities,
    ColumnCount: fill.columns.length,
    KeyColumnNames: [],
    ColumnIdentities: identities,
    RelationshipInfo: [],
  };
  return [
    ["FillEnabled", "l1"],
    ["FillObjectType", "sTable"],
    ["FillToDataModelEnabled", in_model ? "l1" : "l0"],
    ["QueryID", `s${stable_guid(member)}`],
    ["BufferNextRefresh", "l1"],
    ["ResultType", "sTable"],
    ["NameUpdatedAfterFill", "l0"],
    ["FillTarget", `s${fill.table}`],
    ["FilledCompleteResultToWorksheet", "l1"],
    ["RelationshipInfoContainer", `s${JSON.stringify(relationships)}`],
    ["FillStatus", "sComplete"],
    ["FillColumnNames", `s${JSON.stringify(fill.columns)}`],
    ["FillErrorCount", "l0"],
    ["FillErrorCode", "sUnknown"],
    ["FillCount", `l${fill.rows}`],
  ];
}

/** The metadata item of each query, in the order and shape Excel writes. */
function metadata_xml(members: readonly MemberEntry[], digest: string): string {
  const items = members.map(({ member, fill, inModel: in_model }) => {
    const fill_entries = fill
      ? table_fill_values(member, fill, in_model).map(([type, value]) =>
          metadata_entry(type, value),
        )
      : [
          metadata_entry("FillEnabled", "l0"),
          metadata_entry("FillObjectType", "sConnectionOnly"),
          metadata_entry("FillToDataModelEnabled", "l0"),
          metadata_entry("QueryID", `s${stable_guid(member)}`),
          metadata_entry("ResultType", "sTable"),
        ];
    const entries = [
      metadata_entry("IsPrivate", "l0"),
      metadata_entry("LoadToReportDisabled", "l0"),
      ...fill_entries,
      metadata_entry("AddedToDataModel", in_model ? "l1" : "l0"),
    ];
    return `<Item><ItemLocation><ItemType>Formula</ItemType><ItemPath>${escapeXml(`Section1/${member}`)}</ItemPath></ItemLocation><StableEntries>${entries.join("")}</StableEntries></Item>`;
  });

  return `<?xml version="1.0" encoding="utf-8"?><LocalPackageMetadataFile xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><Items><Item><ItemLocation><ItemType>AllFormulas</ItemType><ItemPath/></ItemLocation><StableEntries>${metadata_entry(SECTION_DIGEST_ENTRY, `s${digest}`)}</StableEntries></Item>${items.join("")}</Items></LocalPackageMetadataFile>`;
}

/** The DataMashup binary stream for one section ([MS-QDEFF] 2.2 to 2.6). */
function mashup_binary(section: string, members: readonly MemberEntry[]): Uint8Array {
  const package_parts = zipSync({
    "[Content_Types].xml": utf8.encode(
      `<?xml version="1.0" encoding="utf-8"?><Types xmlns="${CONTENT_TYPES_NS}"><Default Extension="xml" ContentType="text/xml"/><Default Extension="m" ContentType="text/plain"/></Types>`,
    ),
    "Config/Package.xml": utf8.encode(
      '<?xml version="1.0" encoding="utf-8"?><Package xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><Version>2.21.0.0</Version><MinVersion>2.21.0.0</MinVersion><Culture>en-US</Culture></Package>',
    ),
    "Formulas/Section1.m": utf8.encode(section),
  });
  // The defaults of 2.6: privacy levels apply and nothing is pre-approved. Excel writes no
  // WorkbookGroupType; with a nil one, Excel 16.0.20625 refreshes the queries but does not
  // list them in Queries & Connections or in the workbook's Queries collection.
  const permissions = utf8.encode(
    '<?xml version="1.0" encoding="utf-8"?><PermissionList xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><CanEvaluateFuturePackages>false</CanEvaluateFuturePackages><FirewallEnabled>true</FirewallEnabled></PermissionList>',
  );
  const metadata = concat([
    uint32_bytes(BINARY_VERSION),
    length_prefixed(utf8.encode(metadata_xml(members, textDigest(section)))),
    uint32_bytes(0),
  ]);
  // 2.6 allows a one-byte null binding instead of a DPAPI checksum; readers then use default permissions.
  const bindings = Uint8Array.of(0);

  return concat([
    uint32_bytes(BINARY_VERSION),
    length_prefixed(package_parts),
    length_prefixed(permissions),
    length_prefixed(metadata),
    length_prefixed(bindings),
  ]);
}

function guid(): string {
  return `{${crypto.randomUUID().toUpperCase()}}`;
}

interface PowerQueryParts {
  readonly workbookRelationships: ReadonlyArray<{ type: string; target: string }>;
  readonly contentTypeOverrides: ReadonlyArray<{ part: string; contentType: string }>;
  readonly parts: readonly ZipPart[];
  /** Retained parts written with these bytes instead of their own. */
  readonly replaced: ReadonlyMap<string, Uint8Array>;
  readonly tables: ReadonlyMap<string, QueryTableBinding>;
  /** The queries that fill tables, when the data model writes their connections. */
  readonly queryConnections?: readonly QueryConnection[];
}

/** The table each query fills, by its member name in the section. */
function query_fills(
  snapshot: WorkbookSnapshot,
  queries: readonly SavedQuery[],
  members: readonly string[],
): Map<string, TableFill> {
  const tables = new Map(workbook_tables(snapshot).map((entry) => [entry.table.id, entry.table]));
  const fills = new Map<string, TableFill>();
  queries.forEach((query, index) => {
    const table = query.output ? tables.get(query.output.table) : undefined;
    if (table) fills.set(members[index] ?? query.name, table_fill(table));
  });
  return fills;
}

/**
 * Parts to write for the saved queries, or undefined when retained parts are
 * still valid, there are no queries, or no codec is given. Differences
 * between M and the engine are reported as warnings. With `model_tables`,
 * the data model writes `connections.xml`: the queries that fill tables are
 * listed for it instead, and those whose table the model loads say so in
 * their metadata.
 */
function prepare_power_query(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  model_tables: ReadonlySet<string> | undefined,
): PowerQueryParts | undefined {
  const queries = snapshot.workbook.queries ?? [];
  const source = snapshot.workbook.xlsxSource;
  const digest = queriesDigest(queries);
  const codec = context.options?.powerQuery;
  const retained = source?.graphs.find(
    (graph) => graph.queries === digest && relationshipTypeMatches(graph.type, "connections"),
  );
  if (source?.graphs.some((graph) => graph.queries === digest)) {
    // Unchanged retained parts keep their M byte-for-byte; tables still bind to their connections.
    if (!retained || !codec || queries.length === 0) return undefined;
    const members = codec.encode(queries).members;
    // A query table is written in Excel's shape, so its query's metadata must say it fills the
    // table; a file an older writer saved lacks those entries, and they are added.
    const mashup = source.graphs.find(
      (graph) => graph.queries === digest && graph !== retained,
    )?.target;
    const item = mashup === undefined ? undefined : retainedPartBytes(source, mashup);
    const patched = item && filled_mashup_item(item, query_fills(snapshot, queries, members));
    const replaced = new Map(mashup !== undefined && patched ? [[mashup, patched]] : []);
    // When the data model writes connections.xml, it writes these queries' connections again.
    if (model_tables) {
      return {
        workbookRelationships: [],
        contentTypeOverrides: [],
        parts: [],
        replaced,
        tables: new Map(),
        queryConnections: queries.flatMap((query, index) => {
          const member = members[index];
          const table = query.output?.table;
          return member !== undefined && table
            ? [{ member, table, inModel: model_tables.has(table) }]
            : [];
        }),
      };
    }
    return {
      workbookRelationships: [],
      contentTypeOverrides: [],
      parts: [],
      replaced,
      tables: retained_bindings(source, retained.target, queries, members),
    };
  }
  if (queries.length === 0) return undefined;

  if (!codec) {
    queryWarning(
      context,
      "Saved queries were written as table values only; no Power Query codec was given",
    );
    return undefined;
  }

  const exported = codec.encode(queries);
  for (const loss of exported.losses) {
    queryWarning(
      context,
      `Query ${loss.query}${loss.step === null ? "" : ` step ${loss.step + 1}`} differs in Excel: ${loss.code}`,
    );
  }

  const used = new Set((source?.parts ?? []).map((part) => part.name.toLowerCase()));
  let number = 1;
  while (used.has(`customxml/item${number}.xml`) || used.has(`customxml/itemprops${number}.xml`))
    number += 1;

  const tables = new Map<string, QueryTableBinding>();
  const fills = query_fills(snapshot, queries, exported.members);
  const members: MemberEntry[] = queries.map((query, index) => {
    const member = exported.members[index] ?? query.name;
    const fill = fills.get(member);
    const in_model = fill !== undefined && model_tables?.has(query.output?.table ?? "") === true;
    return fill ? { member, fill, inModel: in_model } : { member, inModel: false };
  });

  const item_part = `customXml/item${number}.xml`;
  const props_part = `customXml/itemProps${number}.xml`;
  const item = `<?xml version="1.0" encoding="utf-8"?><DataMashup xmlns="${DATA_MASHUP_NS}">${encode_base64(mashup_binary(exported.section, members))}</DataMashup>`;
  const props = `<?xml version="1.0" encoding="UTF-8" standalone="no"?><ds:datastoreItem ds:itemID="${guid()}" xmlns:ds="${CUSTOM_XML_PROPS_NS}"><ds:schemaRefs><ds:schemaRef ds:uri="${DATA_MASHUP_NS}"/></ds:schemaRefs></ds:datastoreItem>`;
  const item_rels = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="${PACKAGE_RELATIONSHIPS_NS}"><Relationship Id="rId1" Type="${CUSTOM_XML_PROPS_REL}" Target="itemProps${number}.xml"/></Relationships>`;
  const parts: ZipPart[] = [
    { name: item_part, data: utf8.encode(item) },
    { name: props_part, data: utf8.encode(props) },
    { name: `customXml/_rels/item${number}.xml.rels`, data: utf8.encode(item_rels) },
  ];
  const overrides = [
    { part: item_part, contentType: XML_CONTENT },
    { part: props_part, contentType: CUSTOM_XML_PROPS_CONTENT },
    { part: `customXml/_rels/item${number}.xml.rels`, contentType: RELATIONSHIPS_CONTENT },
  ];
  const relationships = [{ type: CUSTOM_XML_REL, target: `../${item_part}` }];

  // A workbook has one connections part; a retained one keeps its other connections.
  const retained_connections = source?.graphs.some(
    (graph) => graph.queries === undefined && relationshipTypeMatches(graph.type, "connections"),
  );
  const bound = members.filter((member) => member.fill !== undefined);
  if (model_tables) {
    const query_connections = queries.flatMap((query, index) => {
      const entry = members[index];
      const table = query.output?.table;
      return entry?.fill && table ? [{ member: entry.member, table, inModel: entry.inModel }] : [];
    });
    return {
      workbookRelationships: relationships,
      contentTypeOverrides: overrides,
      parts,
      replaced: new Map(),
      tables,
      queryConnections: query_connections,
    };
  }
  if (retained_connections) {
    if (bound.length > 0) {
      queryWarning(
        context,
        "Output tables were not bound to their queries because the workbook keeps other data connections",
      );
    }
  } else if (bound.length > 0) {
    const connections = bound.map((member, index) => {
      const id = index + 1;
      const table = queries.find((_query, position) => members[position] === member)?.output?.table;
      if (table) tables.set(table, { connectionId: id });

      return queryConnectionXml(id, member.member);
    });
    parts.push({
      name: "xl/connections.xml",
      data: utf8.encode(
        `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><connections xmlns="${MAIN_NS}">${connections.join("")}</connections>`,
      ),
    });
    overrides.push({ part: "xl/connections.xml", contentType: CONNECTIONS_CONTENT });
    relationships.push({ type: CONNECTIONS_REL, target: "connections.xml" });
  }

  return {
    workbookRelationships: relationships,
    contentTypeOverrides: overrides,
    parts,
    replaced: new Map(),
    tables,
  };
}

/** Connection ids in a retained connections part, by the query each one names. */
function retained_bindings(
  source: NonNullable<WorkbookSnapshot["workbook"]["xlsxSource"]>,
  target: string,
  queries: readonly SavedQuery[],
  members: readonly string[],
): Map<string, QueryTableBinding> {
  const bindings = new Map<string, QueryTableBinding>();
  const bytes = retainedPartBytes(source, target);
  if (!bytes) return bindings;
  const text = utf8_decoder.decode(bytes);

  queries.forEach((query, index) => {
    const member = members[index];
    if (!query.output || member === undefined) return;

    // The connection Excel writes names its query after `Location=`.
    const location = escapeXml(`Location=${member};`);
    for (const match of text.matchAll(
      /<connection\b[^>]*\bid="(\d+)"[^>]*>([\s\S]*?)<\/connection>/gu,
    )) {
      if (match[2]?.includes(location)) {
        bindings.set(query.output.table, { connectionId: Number(match[1]) });
        break;
      }
    }
  });

  return bindings;
}

const METADATA_ITEM = /<Item>([\s\S]*?)<\/Item>/gu;
const XML_ENTITIES: Readonly<Record<string, string>> = {
  "&amp;": "&",
  "&lt;": "<",
  "&gt;": ">",
  "&quot;": '"',
  "&apos;": "'",
};

/** The query a metadata `ItemPath` such as `Section1/Sales` names; Excel writes it URL-encoded. */
function item_members(path: string): string[] {
  const text = path.replace(
    /&(?:amp|lt|gt|quot|apos);/gu,
    (entity) => XML_ENTITIES[entity] ?? entity,
  );
  const [section, member, ...rest] = text.split("/");
  if (section !== "Section1" || member === undefined || rest.length > 0) return [];
  try {
    return [member, decodeURIComponent(member)];
  } catch {
    return [member];
  }
}

/**
 * `xml`, the metadata of a DataMashup, with the fill entries each query item lacks for the
 * table it fills; undefined when no item lacks one. Only those entries are added: every other
 * character stays as it was.
 */
function filled_metadata_xml(
  xml: string,
  fills: ReadonlyMap<string, TableFill>,
): string | undefined {
  let changed = false;
  const result = xml.replace(METADATA_ITEM, (item, body: string) => {
    if (/<ItemType>([^<]*)<\/ItemType>/u.exec(body)?.[1] !== "Formula") return item;
    const path = /<ItemPath>([^<]*)<\/ItemPath>/u.exec(body)?.[1] ?? "";
    const member = item_members(path).find((candidate) => fills.has(candidate));
    const fill = member === undefined ? undefined : fills.get(member);
    if (member === undefined || !fill) return item;
    const present = new Set(
      [...body.matchAll(/<Entry\b[^>]*\bType="([^"]*)"/gu)].map((match) => match[1]),
    );
    const missing = table_fill_values(member, fill, false)
      .filter(([type]) => !present.has(type))
      .map(([type, value]) => metadata_entry(type, value))
      .join("");
    if (missing === "") return item;
    changed = true;
    return item.includes("</StableEntries>")
      ? item.replace("</StableEntries>", `${missing}</StableEntries>`)
      : item.replace(/<StableEntries\s*\/>/u, `<StableEntries>${missing}</StableEntries>`);
  });
  return changed ? result : undefined;
}

function utf16le_bytes(text: string): Uint8Array {
  const bytes = new Uint8Array(2 * text.length);
  const view = new DataView(bytes.buffer);
  for (let index = 0; index < text.length; index++) {
    view.setUint16(2 * index, text.charCodeAt(index), true);
  }
  return bytes;
}

/**
 * A retained DataMashup item whose metadata gains the fill entries it lacks, in the item's
 * own encoding; undefined when it lacks none or cannot be read. The package parts,
 * permissions and permission bindings keep their bytes.
 */
function filled_mashup_item(
  item: Uint8Array,
  fills: ReadonlyMap<string, TableFill>,
): Uint8Array | undefined {
  if (fills.size === 0 || starts_with(item, UTF16_BE_BOM)) return undefined;
  const utf16 = starts_with(item, UTF16_LE_BOM);
  const text = utf16
    ? new TextDecoder("utf-16le").decode(item.subarray(2))
    : new TextDecoder("utf-8", { ignoreBOM: true }).decode(item);
  const match = /(<DataMashup\b[^>]*>)([^<]*)(<\/DataMashup>)/u.exec(text);
  if (!match?.[1] || match[2] === undefined || !match[3]) return undefined;

  const binary = decode_base64(match[2].trim());
  const [package_parts, permissions, metadata, bindings] = streams(binary);
  if (!package_parts || !permissions || !metadata || !bindings) return undefined;
  const xml_length = uint32(new DataView(metadata.buffer, metadata.byteOffset), UINT32_BYTES);
  const xml_end = 2 * UINT32_BYTES + xml_length;
  const xml = new TextDecoder("utf-8", { ignoreBOM: true }).decode(
    metadata.subarray(2 * UINT32_BYTES, xml_end),
  );
  const filled = filled_metadata_xml(xml, fills);
  if (filled === undefined) return undefined;

  const patched = concat([
    binary.subarray(0, UINT32_BYTES),
    length_prefixed(package_parts),
    length_prefixed(permissions),
    length_prefixed(
      concat([
        metadata.subarray(0, UINT32_BYTES),
        length_prefixed(utf8.encode(filled)),
        metadata.subarray(xml_end),
      ]),
    ),
    length_prefixed(bindings),
  ]);
  const patched_text = `${text.slice(0, match.index)}${match[1]}${encode_base64(patched)}${match[3]}${text.slice(match.index + match[0].length)}`;
  return utf16
    ? concat([Uint8Array.from(UTF16_LE_BOM), utf16le_bytes(patched_text)])
    : utf8.encode(patched_text);
}

/**
 * Adds the query parts to the retained-part hook. The query hook only adds
 * workbook relationships, parts and table bindings, so the retained hook's
 * relationship ids for pivot caches stay first and unchanged.
 */
export function withPowerQuery(
  preserved: WorkbookWriteHook | undefined,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  /** The model's tables that saved queries fill, when the data model writes `connections.xml`. */
  modelTables: ReadonlySet<string> | undefined,
): WorkbookWriteHook | undefined {
  const query = prepare_power_query(snapshot, context, modelTables);
  if (!query) return preserved;

  const workbook_xml = preserved?.workbookXml;
  const own_count = preserved?.workbookRelationships?.length ?? 0;
  return {
    ...preserved,
    workbookRelationships: [
      ...(preserved?.workbookRelationships ?? []),
      ...query.workbookRelationships,
    ],
    contentTypeOverrides: [
      ...(preserved?.contentTypeOverrides ?? []),
      ...query.contentTypeOverrides,
    ],
    ...(workbook_xml
      ? { workbookXml: (ids: readonly string[]) => workbook_xml(ids.slice(0, own_count)) }
      : {}),
    *parts() {
      for (const part of preserved?.parts?.() ?? []) {
        const replaced = query.replaced.get(part.name);
        yield replaced ? { name: part.name, data: replaced } : part;
      }
      yield* query.parts;
    },
    // A queryTable part kept from the file is written unchanged before a new one.
    queryTable: (table) => preserved?.queryTable?.(table) ?? query.tables.get(table.id),
    ...(query.queryConnections ? { queryConnections: query.queryConnections } : {}),
  };
}
