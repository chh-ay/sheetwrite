import type {
  CellScalar,
  ChartAnchor,
  PivotDefinition,
  SheetSlicer,
  SheetSnapshot,
  Slicer,
  SlicerItemsWithNoData,
  Timeline,
  TimelineLevel,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import { serialToDate } from "@sheetwrite/core/codec";

import { readDrawingAnchor } from "./chart-read.js";
import type { DrawingChart } from "./chart-write.js";
import { EMU_PER_PIXEL, SPREADSHEET_DRAWING_NS } from "./chart-xml.js";
import { DRAWINGML_NS, MAIN_NS } from "./format.js";
import type { ContentTypeOverride, OpcPackage } from "./opc.js";
import { relationshipTypeMatches } from "./opc.js";
import { samePivotItem } from "./pivot-groups.js";
import type { PivotWrite, ReadPivotTable } from "./pivot.js";
import { checkAbort, emitWarning, isAbort, type XlsxCodecContext } from "./resources.js";
import {
  decodeXstring,
  encodeXstring,
  escapeXml,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
  xmlDescendants,
  xmlLocalName,
} from "./xml.js";
import type { ZipPart } from "./zip.js";

/*
 * Excel's PivotTable slicers and timelines as live `Sheet.slicers`
 * ([MS-XLSX] 2.3.2 to 2.3.5, 2.6.83 and 2.6.113). A slicer or timeline is
 * three parts in Excel: a cache, reached from the workbook, that names the
 * field and the PivotTables it filters; a view in the sheet's slicers or
 * timelines part, which names its cache; and a shape in the sheet's drawing,
 * which names its view. The selection lives in the PivotTables' filters, so
 * the reader takes none from the cache, and the writer writes the cache's
 * selection from the filters. Table slicers stay opaque (slicers.ts).
 */

const X14_NS = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const X15_NS = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const MC_NS = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const SLICER_SHAPE_NS = "http://schemas.microsoft.com/office/drawing/2010/slicer";
const TIMELINE_SHAPE_NS = "http://schemas.microsoft.com/office/drawing/2012/timeslicer";
const A14_NS = "http://schemas.microsoft.com/office/drawing/2010/main";
const SLICER_CACHE_REL = "http://schemas.microsoft.com/office/2007/relationships/slicerCache";
const SLICER_REL = "http://schemas.microsoft.com/office/2007/relationships/slicer";
const TIMELINE_CACHE_REL = "http://schemas.microsoft.com/office/2011/relationships/timelineCache";
const TIMELINE_REL = "http://schemas.microsoft.com/office/2011/relationships/timeline";
const SLICER_CACHE_CONTENT = "application/vnd.ms-excel.slicerCache+xml";
const SLICER_CONTENT = "application/vnd.ms-excel.slicer+xml";
const TIMELINE_CACHE_CONTENT = "application/vnd.ms-excel.timelineCache+xml";
const TIMELINE_CONTENT = "application/vnd.ms-excel.timeline+xml";
/** Ext URIs of the workbook cache lists and worksheet view lists ([MS-XLSX] 2.2.4.11, 2.2.4.12). */
const SLICER_CACHES_EXT = "{BBE1A952-AA13-448e-AADC-164F8A28A991}";
const TIMELINE_CACHES_EXT = "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}";
const SLICER_VIEWS_EXT = "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}";
const TIMELINE_VIEWS_EXT = "{7E03D99C-DC04-49d9-9315-930204A7B6E9}";
/** Excel's default slicer button height, 0.26 inch, in EMU. */
const DEFAULT_ROW_HEIGHT_EMU = 241_300;
const MAX_SLICER_COLUMNS = 20;
/** `ST_TimelineLevel` ([MS-XLSX] 2.6.211) by position. */
const TIMELINE_LEVELS: readonly TimelineLevel[] = ["years", "quarters", "months", "days"];
const XML_DECLARATION = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
const utf8 = new TextEncoder();

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/** A pivot slicer or timeline cache: its kind, its field and the PivotTables it filters. */
interface ReadCache {
  readonly kind: SheetSlicer["kind"];
  readonly pivots: readonly string[];
  readonly field: number;
  /** The cache field name, which a view's caption repeats when the model has none. */
  readonly sourceName: string;
  readonly descending: boolean;
  readonly itemsWithNoData?: SlicerItemsWithNoData;
}

/** What the reader knows when it maps slicers and timelines. */
export interface SlicerReadInput {
  readonly snapshot: WorkbookSnapshot;
  /** `sheetParts[i]` is the worksheet part of `snapshot.sheets[i]`. */
  readonly sheetParts: readonly string[];
  /** `sheetIds[i]` is the workbook `sheetId` of `snapshot.sheets[i]`, which caches name as `tabId`. */
  readonly sheetIds: readonly string[];
  readonly workbookPart: string;
  /** The PivotTable parts the pivot reader modelled. */
  readonly tables: ReadonlyMap<string, ReadPivotTable>;
  readonly metadata: WorkbookSnapshot | null;
  /** Grows a sheet so a slicer anchored past its last cell stays inside it. */
  extendSheet(sheet: SheetSnapshot, row: number, col: number): void;
}

async function read_part(
  package_file: OpcPackage,
  part: string,
  context: XlsxCodecContext,
): Promise<XmlElement | undefined> {
  if (!package_file.archive.has(part)) return undefined;
  try {
    return parseXml(await package_file.readBytes(part), part, context);
  } catch (error) {
    // A malformed part only drops its slicers, with a warning from the
    // caller; resource limits and aborts still fail the import.
    if (error instanceof TypeError && !isAbort(context, error)) return undefined;
    throw error;
  }
}

/** The model field of cache field `source_name`, the same in each connected pivot's cache. */
function cache_field(tables: readonly ReadPivotTable[], source_name: string): number | undefined {
  let field: number | undefined;
  for (const table of tables) {
    const names = xmlChildren(
      xmlChild(table.cache, "cacheFields") ?? table.cache,
      "cacheField",
    ).map((element) => decodeXstring(xmlAttribute(element, "name") ?? ""));
    const index = names.indexOf(source_name);
    if (index < 0 || (field !== undefined && field !== index)) return undefined;
    field = index;
  }
  return field;
}

function read_cache(
  root: XmlElement,
  tables_by_name: (tab_id: string, name: string) => ReadPivotTable | undefined,
): ReadCache | string {
  const timeline = xmlLocalName(root.name) === "timelineCacheDefinition";
  if (xmlDescendants(root, "tableSlicerCache").next().value) return "table";
  const connected: ReadPivotTable[] = [];
  for (const element of xmlDescendants(root, "pivotTable")) {
    const table = tables_by_name(
      xmlAttribute(element, "tabId") ?? "",
      decodeXstring(xmlAttribute(element, "name") ?? ""),
    );
    if (!table) return "a PivotTable it filters was not imported";
    connected.push(table);
  }
  if (connected.length === 0) return "it filters no PivotTable";
  const source_name = decodeXstring(xmlAttribute(root, "sourceName") ?? "");
  const field = cache_field(connected, source_name);
  if (field === undefined) return "its field is not a source field of its PivotTables";
  const tabular = xmlDescendants(root, "tabular").next().value;
  const items_with_no_data: SlicerItemsWithNoData | undefined = !tabular
    ? undefined
    : xmlAttribute(tabular, "showMissing") === "0"
      ? "hide"
      : xmlAttribute(tabular, "crossFilter") === "none"
        ? "show"
        : undefined;
  return {
    kind: timeline ? "timeline" : "slicer",
    pivots: connected.map((table) => table.pivot.id),
    field,
    sourceName: source_name,
    descending: tabular !== undefined && xmlAttribute(tabular, "sortOrder") === "descending",
    ...(items_with_no_data ? { itemsWithNoData: items_with_no_data } : {}),
  };
}

function shown(element: XmlElement, name: string): boolean {
  const value = xmlAttribute(element, name);
  return value === undefined || xmlBoolean(value);
}

function slicer_from_view(view: XmlElement, cache: ReadCache, base: SlicerBase): Slicer {
  const columns = Math.trunc(Number(xmlAttribute(view, "columnCount") ?? 1));
  const row_height = Number(xmlAttribute(view, "rowHeight") ?? DEFAULT_ROW_HEIGHT_EMU);
  const style = xmlAttribute(view, "style");
  return {
    kind: "slicer",
    ...base,
    ...(columns > 1 && columns <= MAX_SLICER_COLUMNS ? { columns } : {}),
    ...(Number.isFinite(row_height) && row_height > 0 && row_height !== DEFAULT_ROW_HEIGHT_EMU
      ? { buttonHeight: row_height / EMU_PER_PIXEL }
      : {}),
    ...(style ? { style } : {}),
    ...(cache.descending ? { descending: true } : {}),
    ...(cache.itemsWithNoData ? { itemsWithNoData: cache.itemsWithNoData } : {}),
  };
}

function timeline_from_view(view: XmlElement, base: SlicerBase): Timeline {
  const level = TIMELINE_LEVELS[Number(xmlAttribute(view, "level") ?? 2)];
  const style = xmlAttribute(view, "style");
  return {
    kind: "timeline",
    ...base,
    ...(shown(view, "showSelectionLabel") ? {} : { showSelectionLabel: false }),
    ...(shown(view, "showTimeLevel") ? {} : { showTimeLevel: false }),
    ...(shown(view, "showHorizontalScrollbar") ? {} : { showScrollbar: false }),
    ...(level && level !== "months" ? { level } : {}),
    ...(style ? { style } : {}),
  };
}

/** What a slicer and a timeline share. */
type SlicerBase = Pick<Slicer, "id" | "name" | "anchor" | "pivots" | "field"> &
  Partial<Pick<Slicer, "caption" | "showHeader">>;

/** The anchors of the slicer and timeline shapes in a sheet's drawings, by view name. */
async function shape_anchors(
  package_file: OpcPackage,
  sheet_part: string,
  sheet: SheetSnapshot,
  context: XlsxCodecContext,
): Promise<Map<string, ChartAnchor>> {
  const anchors = new Map<string, ChartAnchor>();
  for (const relationship of package_file.relationships(sheet_part)) {
    if (relationship.external || !relationshipTypeMatches(relationship.type, "drawing")) continue;
    const drawing = await read_part(package_file, relationship.target, context);
    for (const element of drawing?.children ?? []) {
      const shape =
        xmlDescendants(element, "slicer").next().value ??
        xmlDescendants(element, "timeslicer").next().value;
      const name = shape && xmlAttribute(shape, "name");
      const anchor = name === undefined ? undefined : readDrawingAnchor(element, sheet);
      if (name !== undefined && anchor) anchors.set(decodeXstring(name), anchor);
    }
  }
  return anchors;
}

/**
 * Map the PivotTable slicers and timelines of each sheet onto
 * `sheet.slicers`. A slicer is read when every PivotTable it filters was
 * modelled; preservation drops the parts of those slicers, and keeps the
 * others opaque. Sidecar metadata restores IDs and button widths by name.
 */
export async function readPivotSlicers(
  packageFile: OpcPackage,
  { snapshot, sheetParts, sheetIds, workbookPart, tables, metadata, extendSheet }: SlicerReadInput,
  context: XlsxCodecContext,
): Promise<void> {
  if (tables.size === 0) return;
  const by_name = new Map<string, ReadPivotTable>();
  const table_parts = new Set(tables.keys());
  for (const [order, sheet_part] of sheetParts.entries()) {
    for (const relationship of packageFile.relationships(sheet_part)) {
      const table = tables.get(relationship.target);
      if (table) by_name.set(`${sheetIds[order]}\u0000${table.pivot.name}`, table);
    }
  }
  if (by_name.size === 0 || table_parts.size === 0) return;

  const caches = new Map<string, ReadCache>();
  for (const relationship of packageFile.relationships(workbookPart)) {
    const timeline = relationship.type === TIMELINE_CACHE_REL;
    if (relationship.external || !(timeline || relationship.type === SLICER_CACHE_REL)) continue;
    checkAbort(context);
    const root = await read_part(packageFile, relationship.target, context);
    const name = root && xmlAttribute(root, "name");
    if (!root || name === undefined) continue;
    const read = read_cache(root, (tab_id, pivot) => by_name.get(`${tab_id}\u0000${pivot}`));
    if (typeof read === "string") {
      // Table slicers and slicers over opaque PivotTables stay preserved parts.
      if (read !== "table" && read !== "a PivotTable it filters was not imported") {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `Slicer cache ${decodeXstring(name)} was not imported because ${read}`,
          part: relationship.target,
        });
      }
      continue;
    }
    caches.set(decodeXstring(name), read);
  }
  if (caches.size === 0) return;

  const used_ids = new Set<string>();
  for (const [order, sheet] of snapshot.sheets.entries()) {
    const sheet_part = sheetParts[order];
    if (sheet_part === undefined || sheet.kind === "dashboard") continue;
    const views = packageFile
      .relationships(sheet_part)
      .filter(
        (relationship) =>
          !relationship.external &&
          (relationship.type === SLICER_REL || relationship.type === TIMELINE_REL),
      );
    if (views.length === 0) continue;
    const anchors = await shape_anchors(packageFile, sheet_part, sheet, context);
    const meta_slicers =
      metadata?.sheets.find((candidate) => candidate.id === sheet.id)?.slicers ?? [];
    const slicers: SheetSlicer[] = [];
    for (const relationship of views) {
      const root = await read_part(packageFile, relationship.target, context);
      for (const view of root?.children ?? []) {
        const name = decodeXstring(xmlAttribute(view, "name") ?? "");
        const cache = caches.get(decodeXstring(xmlAttribute(view, "cache") ?? ""));
        const anchor = anchors.get(name);
        if (!cache || !anchor || cache.kind !== xmlLocalName(view.name)) continue;
        // Excel's sheet holds every cell, so a shape may sit past the last one.
        extendSheet(sheet, anchor.row, anchor.col);
        const meta = meta_slicers.find(
          (candidate) => candidate.name === name && candidate.kind === cache.kind,
        );
        let id = meta?.id ?? `xlsx-slicer-${order + 1}-${slicers.length + 1}`;
        for (let suffix = 2; used_ids.has(id); suffix++) id = `${meta?.id ?? id}-${suffix}`;
        used_ids.add(id);
        const caption = xmlAttribute(view, "caption");
        const decoded_caption = caption === undefined ? undefined : decodeXstring(caption);
        const header_attribute = cache.kind === "slicer" ? "showCaption" : "showHeader";
        const base: SlicerBase = {
          id,
          name,
          ...(decoded_caption === undefined || decoded_caption === cache.sourceName
            ? {}
            : { caption: decoded_caption }),
          ...(shown(view, header_attribute) ? {} : { showHeader: false }),
          anchor,
          pivots: [...cache.pivots],
          field: cache.field,
        };
        if (cache.kind === "timeline") {
          slicers.push(timeline_from_view(view, base));
          continue;
        }
        const slicer = slicer_from_view(view, cache, base);
        if (meta?.kind === "slicer" && meta.buttonWidth !== undefined) {
          slicer.buttonWidth = meta.buttonWidth;
        }
        slicers.push(slicer);
      }
    }
    if (slicers.length > 0) sheet.slicers = slicers;
  }
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/** A relationship the writer numbers. */
interface Relationship {
  readonly type: string;
  readonly target: string;
}

/** What one worksheet writes for its slicers and timelines. */
export interface SheetSlicerWrite {
  /** Relationships of its slicers and timelines parts, which `extensions` lists. */
  readonly relationships: readonly Relationship[];
  /** The worksheet `<ext>` elements, for the ids the writer gave `relationships`. */
  extensions(ids: readonly string[]): string[];
  /** The shapes to place in the sheet's drawing; they have no relationship. */
  readonly shapes: readonly DrawingChart[];
}

/** The parts of a save's slicers and timelines, and the places that reference them. */
export interface SlicerWrite {
  sheet(sheetId: string): SheetSlicerWrite | undefined;
  readonly workbookRelationships: readonly Relationship[];
  /** The workbook `<ext>` elements, for the ids the writer gave `workbookRelationships`. */
  workbookExtensions(ids: readonly string[]): string[];
  /** Excel's `#N/A` defined name of each cache, which it requires. */
  readonly definedNames: readonly string[];
  readonly parts: readonly ZipPart[];
  readonly overrides: readonly ContentTypeOverride[];
}

/**
 * The source fields each pivot's cache must list items for, by pivot ID:
 * the fields of its slicers, whose cache items index the pivot cache's, and
 * of its timelines, whose bounds come from them.
 */
export function slicerFields(ordered: readonly SheetSnapshot[]): Map<string, Set<number>> {
  const fields = new Map<string, Set<number>>();
  for (const sheet of ordered) {
    for (const slicer of sheet.slicers ?? []) {
      for (const pivot of slicer.pivots) {
        const set = fields.get(pivot) ?? new Set();
        set.add(slicer.field);
        fields.set(pivot, set);
      }
    }
  }
  return fields;
}

function attribute(name: string, value: string | number): string {
  return ` ${name}="${escapeXml(encodeXstring(String(value)))}"`;
}

/**
 * A defined name Excel accepts for a cache: letters, digits and underscores
 * after a prefix, unique among this save's caches. `workbook_names` holds the
 * workbook's own names, lower-cased: an imported cache's `#N/A` name comes
 * back as one, and the cache takes it again.
 */
function cache_name(
  prefix: string,
  name: string,
  used: Set<string>,
  workbook_names: ReadonlySet<string>,
): { readonly name: string; readonly isWorkbookName: boolean } {
  const stem = `${prefix}${name.replace(/[^\p{L}\p{N}_]/gu, "_")}`;
  let unique = stem;
  for (let suffix = 1; used.has(unique.toLowerCase()); suffix++) unique = `${stem}${suffix}`;
  used.add(unique.toLowerCase());
  return { name: unique, isWorkbookName: workbook_names.has(unique.toLowerCase()) };
}

function iso_day(serial: number): string {
  return `${serialToDate(Math.floor(serial)).toISOString().slice(0, 10)}T00:00:00`;
}

function anchor_xml(slicer: SheetSlicer, object_id: number): string {
  const emu = (pixels: number) => Math.round(pixels * EMU_PER_PIXEL);
  const { anchor } = slicer;
  const [namespace, tag, requires] =
    slicer.kind === "slicer"
      ? [SLICER_SHAPE_NS, "sle:slicer xmlns:sle", `xmlns:a14="${A14_NS}" Requires="a14"`]
      : [
          TIMELINE_SHAPE_NS,
          "tsle:timeslicer xmlns:tsle",
          `xmlns:tsle="${TIMELINE_SHAPE_NS}" Requires="tsle"`,
        ];
  const name = escapeXml(encodeXstring(slicer.name));
  const from = `<xdr:from><xdr:col>${anchor.col}</xdr:col><xdr:colOff>${emu(anchor.offsetX)}</xdr:colOff><xdr:row>${anchor.row}</xdr:row><xdr:rowOff>${emu(anchor.offsetY)}</xdr:rowOff></xdr:from>`;
  const frame = `<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="${object_id}" name="${name}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="${namespace}"><${tag}="${namespace}" name="${name}"/></a:graphicData></a:graphic></xdr:graphicFrame>`;
  return `<xdr:oneCellAnchor xmlns:xdr="${SPREADSHEET_DRAWING_NS}" xmlns:a="${DRAWINGML_NS}">${from}<xdr:ext cx="${emu(anchor.width)}" cy="${emu(anchor.height)}"/><mc:AlternateContent xmlns:mc="${MC_NS}"><mc:Choice ${requires}>${frame}</mc:Choice></mc:AlternateContent><xdr:clientData/></xdr:oneCellAnchor>`;
}

/** The `<pivotTables>` of a cache: each native pivot by its sheet's `sheetId` and its name. */
function pivot_tables_xml(pivots: readonly { tab: number; pivot: PivotDefinition }[]): string {
  return `<pivotTables>${pivots.map(({ tab, pivot }) => `<pivotTable${attribute("tabId", tab)}${attribute("name", pivot.name)}/>`).join("")}</pivotTables>`;
}

function slicer_cache_xml(
  slicer: Slicer,
  name: string,
  source_name: string,
  pivots: readonly { tab: number; pivot: PivotDefinition }[],
  pivot_cache_id: number,
  items: readonly CellScalar[],
): string {
  const first = pivots[0]?.pivot;
  const kept = first?.filters?.find((filter) => filter.field === slicer.field)?.values;
  const selected = (item: CellScalar) => !kept || kept.some((value) => samePivotItem(value, item));
  const no_data =
    slicer.itemsWithNoData === "hide"
      ? ' showMissing="0"'
      : slicer.itemsWithNoData === "show"
        ? ' crossFilter="none"'
        : "";
  const listed = items
    .map((item, index) => `<i x="${index}"${selected(item) ? ' s="1"' : ""}/>`)
    .join("");
  return `${XML_DECLARATION}<slicerCacheDefinition xmlns="${X14_NS}" xmlns:mc="${MC_NS}" mc:Ignorable="x" xmlns:x="${MAIN_NS}"${attribute("name", name)}${attribute("sourceName", source_name)}>${pivot_tables_xml(pivots)}<data><tabular pivotCacheId="${pivot_cache_id}"${slicer.descending ? ' sortOrder="descending"' : ""}${no_data}><items count="${items.length}">${listed}</items></tabular></data></slicerCacheDefinition>`;
}

function timeline_cache_xml(
  timeline: Timeline,
  name: string,
  source_name: string,
  pivots: readonly { tab: number; pivot: PivotDefinition }[],
  pivot_cache_id: number,
  items: readonly CellScalar[],
): string {
  const days = items.filter((item): item is number => typeof item === "number");
  const first_day = Math.min(...days);
  const last_day = Math.max(...days);
  // Excel's bounds run from the first year's start to the next year after the last day.
  const bounds = days.length
    ? `<bounds startDate="${serialToDate(first_day).getUTCFullYear()}-01-01T00:00:00" endDate="${serialToDate(last_day).getUTCFullYear() + 1}-01-01T00:00:00"/>`
    : "";
  const filter = pivots[0]?.pivot.dateFilters?.find((entry) => entry.field === timeline.field);
  const selection = filter
    ? `<selection startDate="${iso_day(filter.start)}" endDate="${iso_day(filter.end)}"/>`
    : "";
  return `${XML_DECLARATION}<timelineCacheDefinition xmlns="${X15_NS}" xmlns:mc="${MC_NS}" mc:Ignorable="x" xmlns:x="${MAIN_NS}"${attribute("name", name)}${attribute("sourceName", source_name)}>${pivot_tables_xml(pivots)}<state minimalRefreshVersion="6" lastRefreshVersion="6" pivotCacheId="${pivot_cache_id}" filterType="${filter ? "dateBetween" : "unknown"}">${selection}${bounds}</state></timelineCacheDefinition>`;
}

function slicer_view_xml(slicer: Slicer, cache: string, source_name: string): string {
  const row_height =
    slicer.buttonHeight === undefined
      ? DEFAULT_ROW_HEIGHT_EMU
      : Math.round(slicer.buttonHeight * EMU_PER_PIXEL);
  return `<slicer${attribute("name", slicer.name)}${attribute("cache", cache)}${attribute("caption", slicer.caption ?? source_name)}${slicer.columns && slicer.columns > 1 ? attribute("columnCount", slicer.columns) : ""}${slicer.showHeader === false ? ' showCaption="0"' : ""}${slicer.style ? attribute("style", slicer.style) : ""} rowHeight="${row_height}"/>`;
}

function timeline_view_xml(timeline: Timeline, cache: string, source_name: string): string {
  const level = TIMELINE_LEVELS.indexOf(timeline.level ?? "months");
  const hidden = (shown: boolean | undefined, name: string) =>
    shown === false ? ` ${name}="0"` : "";
  return `<timeline${attribute("name", timeline.name)}${attribute("cache", cache)}${attribute("caption", timeline.caption ?? source_name)} level="${level}" selectionLevel="${level}"${hidden(timeline.showHeader, "showHeader")}${hidden(timeline.showSelectionLabel, "showSelectionLabel")}${hidden(timeline.showTimeLevel, "showTimeLevel")}${hidden(timeline.showScrollbar, "showHorizontalScrollbar")}${timeline.style ? attribute("style", timeline.style) : ""}/>`;
}

/**
 * Build the parts of every slicer and timeline whose PivotTables were
 * written natively. Returns undefined without any, so a workbook without
 * slicers pays one check per sheet. A slicer with no native PivotTable is
 * not written, with a warning; it stays in Sheetwrite metadata.
 */
export function prepareSlicers(
  snapshot: WorkbookSnapshot,
  ordered: readonly SheetSnapshot[],
  pivots: PivotWrite | undefined,
  context: XlsxCodecContext,
): SlicerWrite | undefined {
  if (!pivots || !ordered.some((sheet) => (sheet.slicers?.length ?? 0) > 0)) return undefined;
  const workbook_names = new Set(
    (snapshot.workbook.namedRanges ?? []).map((named) => named.name.toLowerCase()),
  );
  const owners = new Map<string, { tab: number; pivot: PivotDefinition }>();
  for (const [index, sheet] of ordered.entries()) {
    for (const pivot of sheet.pivots ?? []) owners.set(pivot.id, { tab: index + 1, pivot });
  }
  const used_names = new Set<string>();
  const parts: ZipPart[] = [];
  const overrides: ContentTypeOverride[] = [];
  const workbook_relationships: Relationship[] = [];
  const workbook_kinds: SheetSlicer["kind"][] = [];
  const defined_names: string[] = [];
  const sheets = new Map<string, SheetSlicerWrite>();
  let cache_number = 0;
  for (const [index, sheet] of ordered.entries()) {
    if (sheet.kind === "dashboard" || !sheet.slicers?.length) continue;
    const slicer_views: string[] = [];
    const timeline_views: string[] = [];
    const shapes: DrawingChart[] = [];
    for (const slicer of sheet.slicers) {
      const connected = slicer.pivots.flatMap((id) => {
        const owner = owners.get(id);
        return owner && pivots.pivotCacheIds.has(id) ? [owner] : [];
      });
      const first = connected[0];
      const pivot_cache_id = first && pivots.pivotCacheIds.get(first.pivot.id);
      const source_name = first && pivots.cacheFieldName(first.pivot.id, slicer.field);
      const items = first && pivots.cacheItems(first.pivot.id, slicer.field);
      if (pivot_cache_id === undefined || source_name === undefined || items === undefined) {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `${slicer.kind === "slicer" ? "Slicer" : "Timeline"} ${slicer.name} was not written as an Excel ${slicer.kind} because no PivotTable it filters was written natively; it remains in Sheetwrite metadata`,
          sheet: sheet.name,
        });
        continue;
      }
      cache_number += 1;
      const is_slicer = slicer.kind === "slicer";
      const cache = cache_name(
        is_slicer ? "Slicer_" : "NativeTimeline_",
        slicer.name,
        used_names,
        workbook_names,
      );
      const { name } = cache;
      const cache_part = is_slicer
        ? `xl/slicerCaches/slicerCache${cache_number}.xml`
        : `xl/timelineCaches/timelineCache${cache_number}.xml`;
      const xml = is_slicer
        ? slicer_cache_xml(slicer, name, source_name, connected, pivot_cache_id, items)
        : timeline_cache_xml(slicer, name, source_name, connected, pivot_cache_id, items);
      parts.push({ name: cache_part, data: utf8.encode(xml) });
      overrides.push({
        part: cache_part,
        contentType: is_slicer ? SLICER_CACHE_CONTENT : TIMELINE_CACHE_CONTENT,
      });
      workbook_relationships.push({
        type: is_slicer ? SLICER_CACHE_REL : TIMELINE_CACHE_REL,
        target: cache_part.slice("xl/".length),
      });
      workbook_kinds.push(slicer.kind);
      if (!cache.isWorkbookName) {
        defined_names.push(`<definedName${attribute("name", name)}>#N/A</definedName>`);
      }
      if (is_slicer) slicer_views.push(slicer_view_xml(slicer, name, source_name));
      else timeline_views.push(timeline_view_xml(slicer, name, source_name));
      shapes.push({ anchorXml: (object_id) => anchor_xml(slicer, object_id) });
    }
    if (shapes.length === 0) continue;
    const relationships: Relationship[] = [];
    const list_kinds: SheetSlicer["kind"][] = [];
    const number = index + 1;
    if (slicer_views.length > 0) {
      const part = `xl/slicers/slicer${number}.xml`;
      parts.push({
        name: part,
        data: utf8.encode(
          `${XML_DECLARATION}<slicers xmlns="${X14_NS}" xmlns:mc="${MC_NS}" mc:Ignorable="x" xmlns:x="${MAIN_NS}">${slicer_views.join("")}</slicers>`,
        ),
      });
      overrides.push({ part, contentType: SLICER_CONTENT });
      relationships.push({ type: SLICER_REL, target: `../slicers/slicer${number}.xml` });
      list_kinds.push("slicer");
    }
    if (timeline_views.length > 0) {
      const part = `xl/timelines/timeline${number}.xml`;
      parts.push({
        name: part,
        data: utf8.encode(
          `${XML_DECLARATION}<timelines xmlns="${X15_NS}" xmlns:mc="${MC_NS}" mc:Ignorable="x" xmlns:x="${MAIN_NS}">${timeline_views.join("")}</timelines>`,
        ),
      });
      overrides.push({ part, contentType: TIMELINE_CONTENT });
      relationships.push({ type: TIMELINE_REL, target: `../timelines/timeline${number}.xml` });
      list_kinds.push("timeline");
    }
    sheets.set(sheet.id, {
      relationships,
      shapes,
      extensions: (ids) =>
        list_kinds.map((kind, position) => {
          const id = escapeXml(ids[position] ?? "");
          return kind === "slicer"
            ? `<ext uri="${SLICER_VIEWS_EXT}" xmlns:x14="${X14_NS}"><x14:slicerList><x14:slicer r:id="${id}"/></x14:slicerList></ext>`
            : `<ext uri="${TIMELINE_VIEWS_EXT}" xmlns:x15="${X15_NS}"><x15:timelineRefs><x15:timelineRef r:id="${id}"/></x15:timelineRefs></ext>`;
        }),
    });
  }
  if (parts.length === 0) return undefined;
  return {
    sheet: (sheet_id) => sheets.get(sheet_id),
    workbookRelationships: workbook_relationships,
    workbookExtensions: (ids) => {
      const listed = (kind: SheetSlicer["kind"], tag: string) =>
        workbook_kinds
          .flatMap((entry, position) =>
            entry === kind ? [`<${tag} r:id="${escapeXml(ids[position] ?? "")}"/>`] : [],
          )
          .join("");
      const slicer_caches = listed("slicer", "x14:slicerCache");
      const timeline_caches = listed("timeline", "x15:timelineCacheRef");
      return [
        ...(slicer_caches
          ? [
              `<ext uri="${SLICER_CACHES_EXT}" xmlns:x14="${X14_NS}"><x14:slicerCaches>${slicer_caches}</x14:slicerCaches></ext>`,
            ]
          : []),
        ...(timeline_caches
          ? [
              `<ext uri="${TIMELINE_CACHES_EXT}" xmlns:x15="${X15_NS}"><x15:timelineCacheRefs>${timeline_caches}</x15:timelineCacheRefs></ext>`,
            ]
          : []),
      ];
    },
    definedNames: defined_names,
    parts,
    overrides,
  };
}
