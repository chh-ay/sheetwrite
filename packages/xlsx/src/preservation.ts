import type {
  PivotDefinition,
  SheetId,
  SheetSnapshot,
  WorkbookSnapshot,
  WorkbookTable,
  XlsxSourceDataModel,
  XlsxSourceDefinedName,
  XlsxSourceDependency,
  XlsxSourceGraph,
  XlsxSourceLinks,
  XlsxSourcePart,
  XlsxSourceSnapshot,
} from "@sheetwrite/core";
import { XlsxResourceError } from "@sheetwrite/core/codec";
import { inflateSync } from "fflate";

import { elementXml } from "./chart-xml.js";
import { DATA_MODEL_EXTENSION } from "./data-model.js";
import type { DrawingObject } from "./drawing-write.js";
import { PACKAGE_RELATIONSHIPS_NS } from "./format.js";
import {
  type OpcPackage,
  type OpcRelationship,
  relationshipSourcePart,
  relationshipsPart,
  relationshipTypeMatches,
  resolveRelationshipTarget,
} from "./opc.js";
import {
  externalLinkDigest,
  modelDigest,
  modelNeedKey,
  modelNeeds,
  queriesDigest,
  queryWarning,
} from "./query-digest.js";
import { keptQueryTable, type QueryTableBinding, queryTableLinks } from "./query-table.js";
import { checkAbort, emitWarning, isAbort, type XlsxCodecContext } from "./resources.js";
import { captureSlicers, keepSlicers, type SlicerWrite } from "./slicers.js";
import { sourcePartBytes } from "./source-part.js";
import type { WorkbookWriteHook } from "./writer.js";
import {
  decodeXstring,
  encodeXstring,
  escapeXml,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlLocalName,
} from "./xml.js";
import {
  asciiFold,
  markStoredEntryVerified,
  storedEntryFromBytes,
  type StoredZipEntry,
  validateStoredEntry,
} from "./zip.js";

/*
 * Preservation contract (documented in docs/src/content/docs/import-export/kept-parts-and-round-trips.md):
 * - Parts Sheetwrite does not model are kept as their original compressed ZIP
 *   payloads and written back byte-for-byte; nothing is inflated or recompressed.
 *   One exception: a drawing that also holds modelled charts is kept without
 *   their anchors (drawing-read.ts), and export adds Sheetwrite charts to a
 *   kept drawing, because a worksheet has only one drawing.
 * - VBA, customXml and themes do not read cells and survive every edit.
 * - Images (drawings without charts) follow their sheet's row/column layout.
 * - Charts and pivots read cell values, so any edit to any sheet drops them.
 *   Charts and pivots the reader maps to definitions (drawing-read.ts,
 *   pivot.ts) are not retained here.
 * - An external link part is kept while its link's saved values are as they
 *   were at import; otherwise the writer writes the link from its values.
 * - Excel slicers and timelines are kept while the table column or the kept
 *   PivotTables they filter are (slicers.ts). Their caches and views name
 *   tables and sheets by Excel's numbers, which a save rewrites; a view part
 *   or drawing loses the views and shapes of dropped slicers.
 * - A query table's part is kept while its table and the connections part
 *   are; the writer writes it with the table, its fields renumbered.
 * - Parts that point into worksheets, tables, styles or the workbook part,
 *   whose bytes Sheetwrite rewrites, are dropped with a warning.
 */

type RootOwner = XlsxSourceGraph["owner"];

interface GraphRoot {
  readonly owner: RootOwner;
  readonly sheetId?: string;
  readonly relationship: OpcRelationship;
  readonly cacheId?: string;
  /** Digest of the link that an external link part holds. */
  readonly externalLink?: string;
  /** The table part that a query table part hangs off. */
  readonly tablePart?: string;
}

/** Relationship kinds (the last segment of the OPC type URI) whose part graphs are retained. */
const RETAINED_KINDS: Readonly<Record<XlsxSourceGraph["owner"], ReadonlySet<string>>> = {
  root: new Set(["customXml", "core-properties", "custom-properties"]),
  workbook: new Set([
    "vbaProject",
    "customXml",
    "xmlMaps",
    "connections",
    "pivotCacheDefinition",
    "theme",
    "externalLink",
    "slicerCache",
    "timelineCache",
  ]),
  // Pivot tables have no element in the worksheet XML; Excel finds them through relationships.
  sheet: new Set(["drawing", "pivotTable", "tableSingleCells", "slicer", "timeline"]),
};

/** Whether an internal relationship from `owner` starts a graph this module keeps on save. */
export function isRetainedRelationship(owner: XlsxSourceGraph["owner"], type: string): boolean {
  return RETAINED_KINDS[owner].has(relationship_kind(type));
}

const MACRO_WORKBOOK_CONTENT = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
const RELATIONSHIPS_CONTENT = "application/vnd.openxmlformats-package.relationships+xml";
/** The writer owns these names; a retained part with one of them would collide or go stale. */
const REWRITTEN_PART =
  /^(?:\[content_types\]\.xml|_rels\/\.rels|xl\/workbook\.xml|xl\/_rels\/workbook\.xml\.rels|xl\/styles\.xml|xl\/sharedstrings\.xml|xl\/metadata\.xml|xl\/worksheets\/|xl\/tables\/table\d+\.xml|xl\/comments\d*\.xml|xl\/drawings\/vmldrawing\d*\.vml|xl\/drawings\/_rels\/vmldrawing)/i;
const CHART_CONTENT = /drawingml\.chart/i;
const FNV_OFFSET = 0x811c9dc5;
const FNV_PRIME = 0x01000193;
const SECOND_LANE_SEED = 0x9e3779b9;
const HEX_DIGITS_PER_LANE = 8;
const HEX_RADIX = 16;

/** Frozen parts whose payload CRC and size passed verification in this process. */
const verified_parts = new WeakSet<XlsxSourcePart>();
const relationship_target_cache = new WeakMap<XlsxSourcePart, readonly string[]>();
const parsed_parts = new WeakMap<XlsxSourcePart, XmlElement | undefined>();

function relationship_kind(type: string): string {
  return type.slice(type.lastIndexOf("/") + 1);
}

/** Reused per digest so hashing a number allocates nothing. */
const number_scratch = new Float64Array(1);
const number_words = new Uint32Array(number_scratch.buffer);

/**
 * Order-independent 64-bit fingerprint of a sheet's shape and source values.
 * Each cell is hashed with two FNV-1a lanes and the lanes are summed, so block
 * and cell order do not matter and nothing is sorted or serialized. It guards
 * against stale charts in snapshots edited outside a Store, not against
 * deliberate collisions: whoever can craft a collision can also edit the parts.
 */
function sheetDigest(sheet: SheetSnapshot, scope: "layout" | "values" = "values"): string {
  let low = Math.imul(FNV_OFFSET ^ sheet.rowCount, FNV_PRIME) >>> 0;
  let high = Math.imul(SECOND_LANE_SEED ^ sheet.columns.length, FNV_PRIME) >>> 0;
  const shape = JSON.stringify([
    sheet.columns.map((column) => [column.header, column.width, column.visible]),
    sheet.rowMeta,
    sheet.merges,
  ]);
  for (let index = 0; index < shape.length; index++) {
    low = Math.imul(low ^ shape.charCodeAt(index), FNV_PRIME) >>> 0;
    high = Math.imul(high ^ shape.charCodeAt(index), FNV_PRIME) >>> 0;
  }
  let first = FNV_OFFSET;
  let second = SECOND_LANE_SEED;
  const mix = (word: number): void => {
    first = Math.imul(first ^ word, FNV_PRIME);
    second = Math.imul(second ^ word, FNV_PRIME) ^ (second >>> 15);
  };
  for (const block of scope === "values" ? sheet.cells : []) {
    for (const cell of block.cells) {
      const value = cell.value;
      if (value.kind === "literal" && value.value === null) continue;
      first = FNV_OFFSET;
      second = SECOND_LANE_SEED;
      mix(block.startRow + cell.rowOffset);
      mix(block.startCol + cell.colOffset);
      let text: string | undefined;
      if (value.kind === "formula") text = value.src;
      else if (value.kind === "error") text = value.error;
      else if (typeof value.value === "string") text = value.value;
      else if (typeof value.value === "number") {
        number_scratch[0] = value.value;
        mix(number_words[0] ?? 0);
        mix(number_words[1] ?? 0);
      } else mix(value.value ? 2 : 3);
      // Kind length is not a tag: "literal" and "formula" have the same length.
      const tag =
        value.kind === "formula"
          ? 1
          : value.kind === "error"
            ? 6
            : typeof value.value === "string"
              ? 3
              : typeof value.value === "number"
                ? 4
                : 5;
      mix(tag);
      if (text !== undefined) {
        mix(text.length);
        for (let index = 0; index < text.length; index++) mix(text.charCodeAt(index));
      }
      low = (low + (first >>> 0)) >>> 0;
      high = (high + (second >>> 0)) >>> 0;
    }
  }
  return (
    high.toString(HEX_RADIX).padStart(HEX_DIGITS_PER_LANE, "0") +
    low.toString(HEX_RADIX).padStart(HEX_DIGITS_PER_LANE, "0")
  );
}

const X15_NS = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";

/**
 * Whether the kept data model `model` still fits `snapshot`: nobody changed the data model or its
 * queries, and the pivots over it need nothing that they didn't need at import. Changed cells
 * don't matter: Excel leaves its model as it is too, until the next Refresh All.
 */
function kept_model_fresh(model: XlsxSourceDataModel, snapshot: WorkbookSnapshot): boolean {
  if (model.digest !== modelDigest(snapshot, model.tables)) return false;
  const at_import = new Set(model.needs.map(modelNeedKey));
  return modelNeeds(snapshot, model.needs).every((need) => at_import.has(modelNeedKey(need)));
}

function worksheet_tables(snapshot: WorkbookSnapshot): ReadonlyMap<string, WorkbookTable> {
  const tables = snapshot.sheets.flatMap((sheet) => sheet.tables ?? []);
  return new Map(tables.map((table) => [table.id, table]));
}

/**
 * Whether `snapshot` keeps Excel's model part and it still fits: the export
 * then writes it back as it is.
 */
export function keptDataModelFresh(snapshot: WorkbookSnapshot): boolean {
  const model = snapshot.workbook.xlsxSource?.graphs.find((graph) => graph.dataModel)?.dataModel;
  return model !== undefined && kept_model_fresh(model, snapshot);
}

/**
 * Report the tables a stale kept data model held that only Excel's model
 * has. The workbook's stored tables are left to the model writer, which
 * writes them back or reports each one it cannot.
 */
function model_loss(
  context: XlsxCodecContext,
  graph: XlsxSourceGraph,
  snapshot: WorkbookSnapshot,
): void {
  const stored = new Set(
    (snapshot.workbook.dataModel?.storedTables ?? []).map((table) => table.source.table),
  );
  const model_only =
    graph.dataModel?.tables.filter((table) => table.modelOnly && !stored.has(table.id)) ?? [];
  for (const table of model_only) {
    emitWarning(context, {
      code: "model-loss",
      message: `The table ${table.name} isn't in the saved file. Only Excel's data model had it, and after a change to the data model it can't be written again.`,
      lost: `Data Model table from Excel: ${table.name}`,
      part: graph.target,
    });
  }
}

/**
 * The hidden names by which connections find their worksheet tables. As in Excel, they follow a
 * rename, and keep the bare name of a table that is gone.
 */
function model_names(
  model: XlsxSourceDataModel,
  snapshot: WorkbookSnapshot,
): readonly XlsxSourceDefinedName[] {
  const tables = worksheet_tables(snapshot);
  return model.names.map((entry) => {
    if (entry.worksheetTable === undefined) return entry;
    const table = tables.get(entry.worksheetTable);
    const formula = table === undefined ? entry.formula.replace("[]", "") : `${table.name}[]`;
    return { ...entry, formula };
  });
}

/** The workbook extension that lists a kept data model's tables and active relationships. */
function model_extension(model: XlsxSourceDataModel): string {
  const text = (value: string) => escapeXml(encodeXstring(value));
  const tables = model.tables.map(
    (table) =>
      `<x15:modelTable id="${text(table.id)}" name="${text(table.name)}" connection="${text(table.connection)}"/>`,
  );
  const relationships = model.relationships.map(
    (relationship) =>
      `<x15:modelRelationship fromTable="${text(relationship.fromTable)}" fromColumn="${text(relationship.fromColumn)}" toTable="${text(relationship.toTable)}" toColumn="${text(relationship.toColumn)}"/>`,
  );
  return (
    `<ext uri="${DATA_MODEL_EXTENSION}" xmlns:x15="${X15_NS}"><x15:dataModel><x15:modelTables>${tables.join("")}</x15:modelTables>` +
    (relationships.length > 0
      ? `<x15:modelRelationships>${relationships.join("")}</x15:modelRelationships>`
      : "") +
    "</x15:dataModel></ext>"
  );
}

/** A kept PivotTable part: a pivot Sheetwrite cannot represent, such as one over Excel's data model. */
const PIVOT_TABLE_PART = /^xl\/pivotTables\/pivotTable\d+\.xml$/u;
const PIVOT_CACHE_PART = /\/pivotCacheDefinition\d+\.xml$/u;
const QUERY_TABLE_PART = /^xl\/queryTables\/queryTable\d+\.xml$/u;
const MODEL_PART = /^xl\/model\/[^/]+\.data$/u;

function model_pivot_lost(name: string): string {
  return `PivotTable ${name} over Excel's data model`;
}

/** What a person loses with `pivot`, if it was a PivotTable over the data model in the opened file. */
export function lostModelPivot(
  snapshot: WorkbookSnapshot,
  { id, name }: PivotDefinition,
): string | undefined {
  const graphs = snapshot.workbook.xlsxSource?.graphs ?? [];
  return graphs.some(({ dataModel: kept }) => kept?.pivots.some((pivot) => pivot.id === id))
    ? model_pivot_lost(name)
    : undefined;
}

/** Report that the data model in `part` isn't in the saved file as Excel wrote it. */
export function excelModelLost(context: XlsxCodecContext, part: string, reason: string): void {
  emitWarning(context, {
    code: "model-loss",
    message: `Excel's data model isn't in the saved file as it was, because ${reason}. What only Excel can put in it is lost, such as key performance indicators and perspectives.`,
    lost: "What only Excel can put in its data model",
    part,
  });
}

/**
 * Report a kept graph the export drops. Dropping a kept PivotTable loses a
 * live pivot of the opened file, so the warning names it for the confirm
 * before the file is written; its last values stay as cells.
 */
function drop_warning(context: XlsxCodecContext, part: string, reason: string): void {
  if (MODEL_PART.test(part)) {
    excelModelLost(context, part, reason);
    return;
  }

  if (PIVOT_TABLE_PART.test(part)) {
    emitWarning(context, {
      code: "unsupported-feature",
      message: `A PivotTable from Excel became plain cells: they keep its last values and no longer change. The reason: ${reason}.`,
      part,
      lost: "PivotTable from Excel (its last values stay as cells)",
    });
    return;
  }

  emitWarning(context, {
    code: "unsupported-feature",
    message: `Preserved XLSX part graph ${part} was dropped: ${reason}`,
    part,
    ...(QUERY_TABLE_PART.test(part) ? { lost: "The query that fills a table" } : {}),
  });
}

function graph_roots(
  package_file: OpcPackage,
  workbook_part: string,
  workbook_root: XmlElement,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  link_parts: ReadonlyMap<string, string>,
): GraphRoot[] {
  const roots: GraphRoot[] = [];
  for (const relationship of package_file.relationships("")) {
    if (!relationship.external && isRetainedRelationship("root", relationship.type)) {
      roots.push({ owner: "root", relationship });
    }
  }

  const pivot_caches = xmlChildren(
    xmlChild(workbook_root, "pivotCaches") ?? workbook_root,
    "pivotCache",
  );
  for (const relationship of package_file.relationships(workbook_part)) {
    const kind = relationship_kind(relationship.type);
    if (relationship.external || !isRetainedRelationship("workbook", relationship.type)) continue;
    // External links are added below, in the order formulas number them.
    if (kind === "externalLink") continue;
    if (kind !== "pivotCacheDefinition") {
      roots.push({ owner: "workbook", relationship });
      continue;
    }
    const cache_id = xmlAttribute(
      pivot_caches.find((cache) => xmlAttribute(cache, "id") === relationship.id) ?? workbook_root,
      "cacheId",
    );
    if (cache_id === undefined || !/^\d{1,10}$/.test(cache_id)) {
      drop_warning(context, relationship.target, "its pivot cache id is missing");
    } else roots.push({ owner: "workbook", relationship, cacheId: cache_id });
  }

  const workbook_relationships = package_file.relationships(workbook_part);
  for (const [book, part] of link_parts) {
    const link = snapshot.workbook.externalLinks?.find((candidate) => candidate.book === book);
    const relationship = workbook_relationships.find((candidate) => candidate.target === part);
    if (link && relationship) {
      roots.push({ owner: "workbook", relationship, externalLink: externalLinkDigest(link) });
    }
  }

  const sheets_by_name = new Map(snapshot.sheets.map((sheet) => [sheet.name, sheet.id]));
  for (const declaration of xmlChildren(
    xmlChild(workbook_root, "sheets") ?? workbook_root,
    "sheet",
  )) {
    const sheet_id = sheets_by_name.get(decodeXstring(xmlAttribute(declaration, "name") ?? ""));
    const relationship_id = xmlAttribute(declaration, "id");
    if (sheet_id === undefined || relationship_id === undefined) continue;
    const sheet_part = package_file.relationship(workbook_part, relationship_id).target;
    for (const relationship of package_file.relationships(sheet_part)) {
      if (relationship.external) continue;
      if (isRetainedRelationship("sheet", relationship.type)) {
        roots.push({ owner: "sheet", sheetId: sheet_id, relationship });
      } else if (relationshipTypeMatches(relationship.type, "table")) {
        // A query table hangs off its table part, which the writer writes anew.
        for (const query of package_file.relationships(relationship.target)) {
          if (!query.external && relationshipTypeMatches(query.type, "queryTable")) {
            roots.push({
              owner: "sheet",
              sheetId: sheet_id,
              relationship: query,
              tablePart: relationship.target,
            });
          }
        }
      }
    }
  }
  return roots;
}

/** Internal parts reachable from `target`, or undefined when one is missing or rewritten. */
function reachable_parts(
  package_file: OpcPackage,
  target: string,
  modelled: ReadonlySet<string>,
): string[] | undefined {
  const members = new Set<string>();
  const pending = [target];
  for (let part = pending.pop(); part !== undefined; part = pending.pop()) {
    if (members.has(part)) continue;
    if (!package_file.archive.has(part) || REWRITTEN_PART.test(part)) return undefined;
    members.add(part);
    const relationships = relationshipsPart(part);
    if (package_file.archive.has(relationships)) members.add(relationships);
    for (const relationship of package_file.relationships(part)) {
      if (!relationship.external && !modelled.has(relationship.target))
        pending.push(relationship.target);
    }
  }
  return [...members];
}

/**
 * Record the parts Sheetwrite does not model on an imported snapshot. Only
 * their compressed payloads are copied; worksheet and other modelled parts,
 * including the `modelled` pivot parts, are never retained. Without `hasCells`
 * the engine holds the snapshot's cells, and their values get no fingerprint.
 */
export async function capturePreserved(
  packageFile: OpcPackage,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  hasCells: boolean,
  modelled: ReadonlySet<string>,
  replacements: ReadonlyMap<string, Uint8Array> = new Map(),
  linkParts: ReadonlyMap<string, string> = new Map(),
): Promise<void> {
  const workbook_part = packageFile.officeDocumentPart();
  const workbook_root = parseXml(
    await packageFile.readBytes(workbook_part),
    workbook_part,
    context,
  );
  const roots = graph_roots(
    packageFile,
    workbook_part,
    workbook_root,
    snapshot,
    context,
    linkParts,
  );
  const slicers = await captureSlicers(
    packageFile,
    { part: workbook_part, root: workbook_root },
    roots,
    snapshot,
    modelled,
    replacements,
    context,
  );
  const rewritten = new Map([...replacements, ...(slicers?.replacements ?? [])]);
  const graphs: XlsxSourceGraph[] = [];
  let all_sheets: XlsxSourceDependency[] | undefined;
  const all_sheet_dependencies = (): XlsxSourceDependency[] => {
    all_sheets ??= snapshot.sheets.map((sheet) => ({
      sheetId: sheet.id,
      name: sheet.name,
      scope: "values",
      ...(hasCells ? { digest: sheetDigest(sheet) } : {}),
    }));
    return all_sheets;
  };

  for (const root of roots) {
    checkAbort(context);
    const target = root.relationship.target;
    if (modelled.has(target) || slicers?.dropped.has(target)) continue;
    const parts = reachable_parts(packageFile, target, modelled);
    if (!parts) {
      drop_warning(context, target, "it points at a missing or rewritten part");
      continue;
    }
    let links = slicers?.links.get(target);
    if (root.tablePart !== undefined) {
      links = await query_table_links(
        packageFile,
        root.tablePart,
        target,
        root.sheetId,
        snapshot,
        context,
      );
      if (!links || parts.length !== 1) {
        drop_warning(context, target, "its table or a column it fills was not imported");
        continue;
      }
    }
    const kind = relationship_kind(root.relationship.type);
    const reads_cells =
      (kind.startsWith("pivot") && !(await has_outside_source(packageFile, parts, context))) ||
      parts.some((part) => CHART_CONTENT.test(packageFile.contentType(part) ?? ""));
    const owner =
      root.sheetId === undefined
        ? undefined
        : snapshot.sheets.find((sheet) => sheet.id === root.sheetId);
    let dependencies: XlsxSourceDependency[] = [];
    if (reads_cells) dependencies = all_sheet_dependencies();
    // A query table follows its table, which a save checks; Excel refreshes its rows.
    else if (owner && root.tablePart === undefined) {
      dependencies = [
        {
          sheetId: owner.id,
          name: owner.name,
          scope: "layout",
          digest: sheetDigest(owner, "layout"),
        },
      ];
    }
    graphs.push({
      owner: root.owner,
      ...(root.sheetId === undefined ? {} : { sheetId: root.sheetId }),
      type: root.relationship.type,
      target,
      ...(root.cacheId === undefined ? {} : { cacheId: root.cacheId }),
      ...(root.externalLink === undefined ? {} : { externalLink: root.externalLink }),
      ...(links === undefined ? {} : { links }),
      parts,
      dependencies,
    });
  }

  const units = shared_part_units(graphs);
  const kept: XlsxSourceGraph[] = [];
  const retained = new Map<string, XlsxSourcePart>();
  const compressed_sizes = new Map<string, number>();
  for (const [name, entry] of packageFile.archive.entries) {
    compressed_sizes.set(asciiFold(name), entry.compressedSize);
  }
  let retained_bytes = 0;
  for (const unit of units) {
    const unit_parts = [...new Set(unit.flatMap((graph) => graph.parts))].filter(
      (part) => !retained.has(part),
    );
    const unit_bytes = unit_parts.reduce(
      (total, part) => total + (compressed_sizes.get(asciiFold(part)) ?? 0),
      0,
    );
    if (retained_bytes + unit_bytes > context.limits.maxPreservedBytes) {
      for (const graph of unit) {
        drop_warning(
          context,
          graph.target,
          `retained parts would exceed maxPreservedBytes (${context.limits.maxPreservedBytes})`,
        );
      }
      continue;
    }
    retained_bytes += unit_bytes;
    for (const part of unit_parts) {
      const replacement = rewritten.get(part);
      const entry = replacement
        ? storedEntryFromBytes(replacement)
        : await packageFile.archive.stored(part);
      // Frozen so stores share the part and its verification result instead of copying it.
      retained.set(
        part,
        Object.freeze({
          name: part,
          contentType: part.endsWith(".rels")
            ? RELATIONSHIPS_CONTENT
            : (packageFile.contentType(part) ?? "application/octet-stream"),
          method: entry.method,
          crc32: entry.crc32,
          uncompressedSize: entry.uncompressedSize,
          data: entry.data.toBase64(),
        }),
      );
    }
    kept.push(...unit);
  }

  if (kept.length === 0) return;
  snapshot.workbook.xlsxSource = { parts: [...retained.values()], graphs: kept };
  snapshot.workbook.xlsxSource = admitPreserved(snapshot, context, true);
}

/** Whether the pivots of `parts` take their values from a connection, such as Excel's data model. */
async function has_outside_source(
  package_file: OpcPackage,
  parts: readonly string[],
  context: XlsxCodecContext,
): Promise<boolean> {
  const caches = parts.filter((part) => PIVOT_CACHE_PART.test(part));
  for (const cache of caches) {
    const root = parseXml(await package_file.readBytes(cache), cache, context);
    const source = xmlChild(root, "cacheSource");
    if (!source || xmlAttribute(source, "type") !== "external") return false;
  }
  return caches.length > 0;
}

/** The table and columns that the imported query table `part` fills, or undefined. */
async function query_table_links(
  package_file: OpcPackage,
  table_part: string,
  part: string,
  sheet_id: string | undefined,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): Promise<XlsxSourceLinks | undefined> {
  try {
    return queryTableLinks(
      parseXml(await package_file.readBytes(table_part), table_part, context),
      parseXml(await package_file.readBytes(part), part, context),
      snapshot.sheets.find((sheet) => sheet.id === sheet_id)?.tables ?? [],
    );
  } catch (error) {
    if (isAbort(context, error) || !(error instanceof Error)) throw error;
    return undefined;
  }
}

/**
 * Group the graphs that share a part (a pivot table and its cache), so they
 * are kept or dropped together.
 */
function shared_part_units(graphs: readonly XlsxSourceGraph[]): XlsxSourceGraph[][] {
  const units: XlsxSourceGraph[][] = [];
  const unit_of_part = new Map<string, XlsxSourceGraph[]>();
  for (const graph of graphs) {
    let unit: XlsxSourceGraph[] | undefined;
    for (const part of graph.parts) {
      const other = unit_of_part.get(part);
      if (!other || other === unit) continue;
      if (!unit) unit = other;
      else {
        unit.push(...other);
        for (const moved of other)
          for (const moved_part of moved.parts) unit_of_part.set(moved_part, unit);
        units.splice(units.indexOf(other), 1);
      }
    }
    if (!unit) {
      unit = [];
      units.push(unit);
    }
    unit.push(graph);
    for (const part of graph.parts) unit_of_part.set(part, unit);
  }
  return units;
}

function stored_entry(part: XlsxSourcePart): StoredZipEntry {
  const data = Uint8Array.fromBase64(part.data);
  return {
    method: part.method,
    crc32: part.crc32,
    compressedSize: data.byteLength,
    uncompressedSize: part.uncompressedSize,
    data,
  };
}

function part_bytes(part: XlsxSourcePart): Uint8Array {
  const entry = stored_entry(part);
  return entry.method === 0
    ? entry.data
    : inflateSync(entry.data, { out: new Uint8Array(entry.uncompressedSize) });
}

/** Largest `cNvPr` id; drawing object ids must stay unique within one drawing part. */
function max_object_id(element: XmlElement): number {
  let maximum =
    xmlLocalName(element.name) === "cNvPr" ? Number(xmlAttribute(element, "id")) || 0 : 0;
  for (const child of element.children) maximum = Math.max(maximum, max_object_id(child));
  return maximum;
}

/**
 * Rewrite a kept drawing and its relationships so they also hold `objects`.
 * The kept anchors stay as parsed; new relationship ids skip the kept ones.
 */
function append_objects_to_drawing(
  name: string,
  drawing: Uint8Array,
  relationships: Uint8Array | undefined,
  objects: readonly DrawingObject[],
  context: XlsxCodecContext,
): Map<string, Uint8Array> {
  const relationships_name = relationshipsPart(name);
  const root = parseXml(drawing, name, context);
  const relationships_root = relationships
    ? parseXml(relationships, relationships_name, context)
    : undefined;
  const used_ids = new Set(
    (relationships_root?.children ?? []).map((entry) => xmlAttribute(entry, "Id")),
  );

  let object_id = max_object_id(root);
  let next_id = 1;
  let anchors = "";
  let added = "";
  for (const object of objects) {
    const ids = object.targets.map(({ type, target }) => {
      while (used_ids.has(`rId${next_id}`)) next_id += 1;
      const id = `rId${next_id++}`;
      added += `<Relationship Id="${id}" Type="${escapeXml(type)}" Target="${escapeXml(target)}"/>`;
      return id;
    });
    anchors += object.anchorXml(++object_id, ids);
  }

  const relationships_xml = relationships_root
    ? elementXml(relationships_root, added)
    : `<Relationships xmlns="${PACKAGE_RELATIONSHIPS_NS}">${added}</Relationships>`;
  const encoder = new TextEncoder();
  return new Map([
    [name, encoder.encode(elementXml(root, anchors))],
    [relationships_name, encoder.encode(relationships_xml)],
  ]);
}

/** A kept part parsed, or undefined when it does not parse; cached per frozen part. */
function parsed_part(
  part: XlsxSourcePart | undefined,
  context: XlsxCodecContext,
): XmlElement | undefined {
  if (!part) return undefined;
  if (parsed_parts.has(part)) return parsed_parts.get(part);
  let root: XmlElement | undefined;
  try {
    root = parseXml(part_bytes(part), part.name, context);
  } catch (error) {
    if (isAbort(context, error)) throw error;
    if (!(error instanceof TypeError || error instanceof XlsxResourceError)) throw error;
  }
  if (Object.isFrozen(part)) parsed_parts.set(part, root);
  return root;
}

/** Internal targets of a `.rels` part; parsed once per frozen part. */
function relationship_targets(
  name: string,
  part: XlsxSourcePart,
  context: XlsxCodecContext,
): readonly string[] {
  const cached = relationship_target_cache.get(part);
  if (cached) return cached;
  const bytes = part_bytes(part);
  const source_part = relationshipSourcePart(name);
  const targets = xmlChildren(parseXml(bytes, name, context), "Relationship").flatMap(
    (relationship) =>
      xmlAttribute(relationship, "TargetMode") === "External"
        ? []
        : [resolveRelationshipTarget(source_part, xmlAttribute(relationship, "Target") ?? "")],
  );
  if (Object.isFrozen(part)) relationship_target_cache.set(part, targets);
  return targets;
}

/**
 * Check a graph from a possibly untrusted snapshot: payload CRCs and sizes, and
 * that its relationships parse and stay inside the graph. Returns why the
 * graph is dropped, or undefined to keep it.
 */
function verify_graph(
  graph: XlsxSourceGraph,
  parts_by_name: ReadonlyMap<string, XlsxSourcePart>,
  context: XlsxCodecContext,
): string | undefined {
  try {
    return graph_problem(graph, parts_by_name, context);
  } catch (error) {
    // Corrupt, over-limit or malformed parts drop only their graph, so a
    // persisted workbook still opens; abort errors still fail the whole operation.
    if (isAbort(context, error)) throw error;
    if (error instanceof TypeError || error instanceof XlsxResourceError) return error.message;
    throw error;
  }
}

/**
 * The first problem of a graph, or undefined. Payload and relationship results
 * are cached per frozen part, whose bytes cannot change, so saving the same
 * workbook again is free.
 */
function graph_problem(
  graph: XlsxSourceGraph,
  parts_by_name: ReadonlyMap<string, XlsxSourcePart>,
  context: XlsxCodecContext,
): string | undefined {
  const members = new Set(graph.parts);
  for (const name of graph.parts) {
    if (REWRITTEN_PART.test(name)) return `${name} is a part Sheetwrite rewrites`;
    const part = parts_by_name.get(name);
    if (!part) return `${name} is missing`;
    if (!verified_parts.has(part)) {
      validateStoredEntry(stored_entry(part), context);
      if (Object.isFrozen(part)) verified_parts.add(part);
    }
    if (!name.endsWith(".rels")) continue;
    const outside = relationship_targets(name, part, context).find(
      (target) => !members.has(target),
    );
    if (outside !== undefined) return `${name} points outside its graph at ${outside}`;
  }
  return undefined;
}

/** The retained graphs a save writes back, and what the writer needs to write them. */
interface PreservedSelection {
  readonly graphs: readonly XlsxSourceGraph[];
  readonly parts: readonly XlsxSourcePart[];
  readonly partsByName: ReadonlyMap<string, XlsxSourcePart>;
  /** Workbook paths of the kept external link parts, by link digest. */
  readonly linkBooks: ReadonlyMap<string, string>;
  readonly slicers?: SlicerWrite;
  /** Kept query table parts, by the ID of the table they fill. */
  readonly queryTables: ReadonlyMap<string, QueryTableBinding>;
  /**
   * The hidden names of the worksheet tables a kept Excel data model loads,
   * which the kept connections name, whether or not its part is written.
   */
  readonly modelNames: readonly XlsxSourceDefinedName[];
}

/**
 * Decide, after snapshot validation, which retained graphs a save writes back.
 * `tracked` is true only when core built the snapshot from a live Store for this
 * call: the Store already dropped graphs on each commit, so no cell is read.
 * Other snapshots are compared with the import fingerprints, O(cells).
 * `loading` is true when a store loads the snapshot rather than a save
 * writing it. Cell values aren't compared then, because the store that saved
 * the document had dropped every stale graph. Excel's data model stays then even
 * if it was changed, so that a later save knows what it can't write again.
 */
function select_preserved(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  tracked: boolean,
  loading = false,
  has_other_measures = false,
): PreservedSelection | undefined {
  const source: XlsxSourceSnapshot | undefined = snapshot.workbook.xlsxSource;
  if (!source) return undefined;
  for (const target of source.dropped ?? []) {
    drop_warning(context, target, "an edit changed data it depends on");
  }

  const sheets = new Map(snapshot.sheets.map((sheet) => [sheet.id, sheet]));
  const digests = new Map<string, string>();
  const saved_queries = queriesDigest(snapshot.workbook.queries);
  const link_books = new Map(
    (snapshot.workbook.externalLinks ?? []).map((link) => [externalLinkDigest(link), link.book]),
  );
  const parts_by_name = new Map(source.parts.map((part) => [part.name, part]));
  const valid = new Set<XlsxSourceGraph>();
  for (const graph of source.graphs) {
    checkAbort(context);
    // Query definitions changed since import, so the retained Power Query parts are stale.
    if (graph.queries !== undefined && graph.queries !== saved_queries) {
      queryWarning(
        context,
        `Retained Power Query part ${graph.target} was dropped because the saved queries changed; output tables are written as values`,
        graph.target,
      );
      continue;
    }
    // The link's values changed since import, so the export writes it from the model.
    if (graph.externalLink !== undefined && !link_books.has(graph.externalLink)) {
      drop_warning(context, graph.target, "the saved values of its link changed");
      continue;
    }
    // Excel's data model changed since import, so the export writes Sheetwrite's.
    if (
      graph.dataModel !== undefined &&
      !loading &&
      !has_other_measures &&
      !kept_model_fresh(graph.dataModel, snapshot)
    ) {
      model_loss(context, graph, snapshot);
      continue;
    }

    let reason: string | undefined;
    if (graph.sheetId !== undefined && !sheets.has(graph.sheetId)) reason = "its sheet was removed";
    for (const dependency of graph.dependencies) {
      if (reason) break;
      const sheet = sheets.get(dependency.sheetId);
      if (!sheet) reason = "a sheet it reads was removed";
      else if (dependency.scope === "values" && sheet.name !== dependency.name)
        reason = "a sheet it reads was renamed";
      else if (!tracked && !(loading && dependency.scope === "values")) {
        if (dependency.digest === undefined) {
          reason = "without a store, nothing shows whether the cells it reads are still the same";
          break;
        }
        const key = `${sheet.id}:${dependency.scope}`;
        let digest = digests.get(key);
        if (digest === undefined) {
          digest = sheetDigest(sheet, dependency.scope);
          digests.set(key, digest);
        }
        if (digest !== dependency.digest) reason = "an edit changed data it depends on";
      }
    }
    reason ??= verify_graph(graph, parts_by_name, context);
    if (reason) drop_warning(context, graph.target, reason);
    else valid.add(graph);
  }

  // Whole `shared_part_units` are dropped once the retained-byte cap is reached.
  const graphs: XlsxSourceGraph[] = [];
  const counted = new Set<string>();
  let retained_bytes = 0;
  for (const unit of shared_part_units(source.graphs)) {
    if (!unit.every((graph) => valid.has(graph))) {
      for (const graph of unit) {
        if (valid.has(graph))
          drop_warning(context, graph.target, "a graph sharing its parts was dropped");
      }
      continue;
    }
    const unit_parts = new Set(
      unit.flatMap((graph) => graph.parts).filter((name) => !counted.has(name)),
    );
    let unit_bytes = 0;
    for (const name of unit_parts)
      unit_bytes += ((parts_by_name.get(name)?.data.length ?? 0) * 3) / 4;
    if (retained_bytes + unit_bytes > context.limits.maxPreservedBytes) {
      for (const graph of unit) {
        drop_warning(
          context,
          graph.target,
          `retained parts would exceed maxPreservedBytes (${context.limits.maxPreservedBytes})`,
        );
      }
      continue;
    }
    retained_bytes += unit_bytes;
    for (const name of unit_parts) counted.add(name);
    graphs.push(...unit);
  }

  // Slicers and query tables also need the tables, columns and graphs they name.
  const read = (name: string) => parsed_part(parts_by_name.get(name), context);
  const slicers = keepSlicers(graphs, read, snapshot);
  const linked_drops = new Map(slicers?.dropped);
  const query_tables = new Map<string, QueryTableBinding>();
  const connections = graphs.some(
    (graph) => graph.owner === "workbook" && relationship_kind(graph.type) === "connections",
  );
  for (const graph of graphs) {
    if (graph.owner !== "sheet" || relationship_kind(graph.type) !== "queryTable") continue;
    const part = parts_by_name.get(graph.target);
    const root = read(graph.target);
    const table = sheets
      .get(graph.sheetId ?? "")
      ?.tables?.find((candidate) => candidate.id === graph.links?.table);
    const binding = !connections
      ? "its connection was dropped"
      : part && root
        ? keptQueryTable(part_bytes(part), root, graph.links, table)
        : "it cannot be read";
    if (typeof binding === "string") linked_drops.set(graph, binding);
    else if (table) query_tables.set(table.id, binding);
  }
  for (const [graph, reason] of linked_drops) drop_warning(context, graph.target, reason);
  const kept = graphs.filter((graph) => !linked_drops.has(graph));
  if (kept.length === 0) return undefined;

  const members = new Set(kept.flatMap((graph) => graph.parts));
  return {
    graphs: kept,
    parts: source.parts.filter((part) => members.has(part.name)),
    partsByName: parts_by_name,
    linkBooks: link_books,
    ...(slicers ? { slicers } : {}),
    queryTables: query_tables,
    modelNames: source.graphs.flatMap((graph) =>
      graph.dataModel ? model_names(graph.dataModel, snapshot) : [],
    ),
  };
}

/** Whether `connection` belongs to Excel's data model: the model itself, or the source of a table in it. */
function is_model_connection(connection: XmlElement): boolean {
  const extensions = xmlChildren(xmlChild(connection, "extLst") ?? connection, "ext");
  const own = extensions.flatMap((extension) => xmlChildren(extension, "connection"));
  return own.some(
    (extension) =>
      xmlAttribute(extension, "model") === "1" ||
      xmlChild(extension, "rangePr") !== undefined ||
      (xmlAttribute(connection, "type") === "100" && xmlAttribute(extension, "id") !== undefined),
  );
}

/**
 * `snapshot` for a file that gets no data model: without the kept connections to the model and the
 * kept pivots over it, with a warning when the opened file had a model. Excel refuses a file with
 * connections to a model that isn't there.
 */
export function withoutModelConnections(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): WorkbookSnapshot {
  const source = snapshot.workbook.xlsxSource;
  const model =
    source?.graphs.find((entry) => entry.dataModel)?.target ??
    source?.dropped?.find((part) => MODEL_PART.test(part));
  if (model !== undefined) {
    emitWarning(context, {
      code: "model-loss",
      message:
        "The saved file has no data model for Excel any more. In Excel, nothing that uses it can be refreshed.",
      lost: "Excel's data model",
      part: model,
    });
    for (const { name, source: read } of snapshot.sheets.flatMap((sheet) => sheet.pivots ?? [])) {
      if (!("model" in read)) continue;
      emitWarning(context, {
        code: "model-loss",
        message: `The pivot table ${name} no longer works in Excel, because the saved file has no data model.`,
        lost: model_pivot_lost(name),
      });
    }
  }
  const graph = source?.graphs.find((entry) => relationship_kind(entry.type) === "connections");
  const part = source?.parts.find((entry) => entry.name === graph?.target);
  const root = parsed_part(part, context);
  if (!source || !graph || !part || !root) return snapshot;
  const connections = xmlChildren(root, "connection");
  const others = connections.filter((connection) => !is_model_connection(connection));
  if (others.length === connections.length) return snapshot;

  const other_ids = new Set(others.map((connection) => xmlAttribute(connection, "id")));
  const over_model = (name: string) => {
    if (!PIVOT_CACHE_PART.test(name)) return false;
    const cache = parsed_part(
      source.parts.find((entry) => entry.name === name),
      context,
    );
    const from = cache && xmlChild(cache, "cacheSource");
    return (
      from !== undefined &&
      xmlAttribute(from, "type") === "external" &&
      !other_ids.has(xmlAttribute(from, "connectionId"))
    );
  };
  const graphs = source.graphs.filter((entry) => {
    if (entry === graph) return others.length > 0;
    if (!entry.parts.some(over_model)) return true;
    if (PIVOT_TABLE_PART.test(entry.target)) {
      drop_warning(context, entry.target, "the saved file has no data model for Excel any more");
    }
    return false;
  });

  const entry = storedEntryFromBytes(
    new TextEncoder().encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>${elementXml({ ...root, children: others })}`,
    ),
  );
  const rewritten = {
    ...part,
    method: entry.method,
    crc32: entry.crc32,
    uncompressedSize: entry.uncompressedSize,
    data: entry.data.toBase64(),
  };
  const xlsx_source = {
    ...source,
    parts: source.parts.map((one) => (one === part ? rewritten : one)),
    graphs: graphs.map((one) =>
      one.dataModel ? { ...one, dataModel: { ...one.dataModel, names: [] } } : one,
    ),
  };
  return { ...snapshot, workbook: { ...snapshot.workbook, xlsxSource: xlsx_source } };
}

/**
 * The writer hook for the retained graphs a save writes back; see `select_preserved`. With
 * `hasOtherMeasures`, Excel's data model stays although its measures changed: the caller writes them.
 */
export function preparePreserved(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  tracked: boolean,
  hasOtherMeasures = false,
): WorkbookWriteHook | undefined {
  const selection = select_preserved(snapshot, context, tracked, false, hasOtherMeasures);
  if (!selection) return undefined;
  const {
    graphs,
    parts,
    partsByName: parts_by_name,
    linkBooks: link_books,
    slicers,
    queryTables: query_tables,
    modelNames: model_names,
  } = selection;
  // The writer writes kept query table parts with their tables, under its own names.
  const query_parts = new Set(
    graphs.flatMap((graph) => (relationship_kind(graph.type) === "queryTable" ? graph.parts : [])),
  );
  const sheet_numbers = new Map<SheetId, number>();
  const table_numbers = new Map<string, number>();
  const workbook_graphs = graphs.filter((graph) => graph.owner === "workbook");
  const absolute = (graph: XlsxSourceGraph) => ({ type: graph.type, target: `/${graph.target}` });
  const rewritten = new Map<string, Uint8Array>(slicers?.rewritten);
  const kept_model = workbook_graphs.find((graph) => graph.dataModel !== undefined)?.dataModel;
  return {
    ...(kept_model
      ? { keptDataModel: kept_model, workbookExtensions: [model_extension(kept_model)] }
      : {}),
    // The kept connections name the model's worksheet tables by these names, model or not.
    ...(model_names.length > 0
      ? {
          definedNames: model_names.map(
            (name) =>
              `<definedName name="${escapeXml(encodeXstring(name.name))}" hidden="1">${escapeXml(encodeXstring(name.formula))}</definedName>`,
          ),
        }
      : {}),
    keptPartNames: new Set(parts.map((part) => part.name.toLowerCase())),
    rootRelationships: graphs.filter((graph) => graph.owner === "root").map(absolute),
    workbookRelationships: workbook_graphs.map(absolute),
    externalBooks: workbook_graphs.flatMap((graph) =>
      graph.externalLink === undefined ? [] : [link_books.get(graph.externalLink) ?? ""],
    ),
    ...(slicers ? { slicerCacheNames: slicers.cacheNames } : {}),
    workbookXml(ids) {
      const pivot_caches = workbook_graphs.flatMap((graph, index) =>
        graph.cacheId === undefined
          ? []
          : [
              `<pivotCache cacheId="${escapeXml(graph.cacheId)}" r:id="${escapeXml(ids[index] ?? "")}"/>`,
            ],
      );
      const external_references = workbook_graphs.flatMap((graph, index) =>
        graph.externalLink === undefined
          ? []
          : [`<externalReference r:id="${escapeXml(ids[index] ?? "")}"/>`],
      );
      return {
        pivotCaches: pivot_caches,
        externalReferences: external_references,
        slicerLists: slicers?.workbookLists(workbook_graphs, ids) ?? {},
      };
    },
    appendDrawingObjects(sheet, objects) {
      const graph = graphs.find(
        (entry) => entry.sheetId === sheet.id && relationshipTypeMatches(entry.type, "drawing"),
      );
      const drawing = graph && parts_by_name.get(graph.target);
      if (!drawing) return false;

      const drawing_relationships = parts_by_name.get(relationshipsPart(drawing.name));
      const relationships_bytes =
        rewritten.get(relationshipsPart(drawing.name)) ??
        (drawing_relationships && part_bytes(drawing_relationships));
      for (const [name, bytes] of append_objects_to_drawing(
        drawing.name,
        rewritten.get(drawing.name) ?? part_bytes(drawing),
        relationships_bytes,
        objects,
        context,
      )) {
        rewritten.set(name, bytes);
      }
      return true;
    },
    sheet(sheet, part) {
      sheet_numbers.set(sheet.id, part.sheetNumber);
      for (const [index, table] of (sheet.tables ?? []).entries()) {
        table_numbers.set(table.id, part.firstTableId + index);
      }
      const sheet_graphs = graphs.filter(
        (graph) =>
          graph.owner === "sheet" && graph.sheetId === sheet.id && !query_parts.has(graph.target),
      );
      if (sheet_graphs.length === 0) return undefined;
      return {
        relationships: sheet_graphs.map(absolute),
        beforeLegacyDrawing(ids) {
          const drawing = sheet_graphs.findIndex((graph) =>
            relationshipTypeMatches(graph.type, "drawing"),
          );
          return drawing < 0 ? "" : `<drawing r:id="${escapeXml(ids[drawing] ?? "")}"/>`;
        },
        slicerLists: (ids) => slicers?.sheetLists(sheet_graphs, ids) ?? {},
      };
    },
    queryTable: (table) => query_tables.get(table.id),
    contentTypeOverrides: [
      ...parts
        .filter((part) => !part.name.endsWith(".rels") && !query_parts.has(part.name))
        .map((part) => ({ part: part.name, contentType: part.contentType })),
      // The VBA relationship lives in a Microsoft namespace, not the OOXML one.
      ...(workbook_graphs.some((graph) => relationship_kind(graph.type) === "vbaProject")
        ? [{ part: "xl/workbook.xml", contentType: MACRO_WORKBOOK_CONTENT }]
        : []),
    ],
    *parts() {
      // Every sheet is written by now, so Excel's sheet and table numbers are known.
      const renumbered = slicers?.renumbered({
        sheet: (id) => sheet_numbers.get(id),
        table: (id) => table_numbers.get(id),
      });
      for (const [name, bytes] of [...rewritten, ...(renumbered ?? [])]) {
        yield { name, data: bytes };
      }
      for (const part of parts) {
        if (rewritten.has(part.name) || renumbered?.has(part.name) || query_parts.has(part.name))
          continue;
        const stored = stored_entry(part);
        // verify_graph checked these exact bytes; spare the writer a second inflate.
        markStoredEntryVerified(stored);
        yield { name: part.name, stored };
      }
    },
  };
}

/** Validate external values and payloads before a store relies on edit-time pruning. */
export function admitPreserved(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  tracked = false,
): XlsxSourceSnapshot | undefined {
  const source = snapshot.workbook.xlsxSource;
  if (!source) return undefined;
  const kept = new Set(select_preserved(snapshot, context, tracked, true)?.graphs);
  const graphs = source.graphs.filter((graph) => kept.has(graph));
  const members = new Set(graphs.flatMap((graph) => graph.parts));
  const dropped = new Set(source.dropped);
  for (const graph of source.graphs) if (!kept.has(graph)) dropped.add(graph.target);
  return {
    parts: source.parts.filter((part) => members.has(part.name)),
    graphs,
    ...(dropped.size ? { dropped: [...dropped] } : {}),
  };
}

/** The bytes of retained part `name`, inflated. */
export function retainedPartBytes(
  source: NonNullable<WorkbookSnapshot["workbook"]["xlsxSource"]>,
  name: string,
): Uint8Array | undefined {
  const part = source.parts.find((candidate) => candidate.name === name);
  return part === undefined ? undefined : sourcePartBytes(part);
}
