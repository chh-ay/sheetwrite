import type {
  SheetId,
  WorkbookSnapshot,
  WorkbookTable,
  XlsxSourceGraph,
  XlsxSourceLinks,
} from "@sheetwrite/core";
import { workbookTableNameKey } from "@sheetwrite/core/codec";

import { elementXml } from "./chart-xml.js";
import type { OpcPackage, OpcRelationship } from "./opc.js";
import { emitWarning, isAbort, type XlsxCodecContext } from "./resources.js";
import {
  decodeXstring,
  escapeXml,
  parseXml,
  withXmlAttributes,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
  xmlLocalName,
} from "./xml.js";

/*
 * Excel slicers and timelines ([MS-XLSX] 2.1.4, 2.1.5, 2.3.2 and 2.3.5).
 * Sheetwrite does not model them; it keeps their parts so Excel reopens them:
 * - a slicer or timeline cache, reached from the workbook, names the table
 *   column or the PivotTables it filters;
 * - a slicers or timelines part, reached from a worksheet, holds the views on
 *   that sheet, and each view names its cache;
 * - the sheet's drawing holds one shape per view, by view name;
 * - the workbook and worksheet `extLst` list the caches and the view parts.
 * A cache is kept while its table column, or each PivotTable it filters, is
 * kept; a view while its cache is; a shape while its view is. Excel numbers
 * tables and sheets, so a save writes the numbers of the new file.
 */

/** The slicer lists of the workbook and of a worksheet: PivotTable slicers, table slicers and timelines. */
export type ListKind = "pivot" | "table" | "timeline";

/** Relationship ids by the list that names them. */
export type SlicerLists = Readonly<Partial<Record<ListKind, readonly string[]>>>;

const X14_NS = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const X15_NS = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const XML_DECLARATION = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
/** Ext URIs of the workbook lists of caches ([MS-XLSX] 2.2.4.11), in Excel's order. */
const CACHE_LISTS: Readonly<Record<ListKind, string>> = {
  pivot: "{BBE1A952-AA13-448e-AADC-164F8A28A991}",
  table: "{46BE6895-7355-4a93-B00E-2C351335B9C9}",
  timeline: "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}",
};
/** Ext URIs of the worksheet lists of view parts ([MS-XLSX] 2.2.4.12), in Excel's order. */
const VIEW_LISTS: Readonly<Record<ListKind, string>> = {
  pivot: "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}",
  table: "{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}",
  timeline: "{7E03D99C-DC04-49d9-9315-930204A7B6E9}",
};
const LIST_ORDER: readonly ListKind[] = ["pivot", "table", "timeline"];
const CACHE_KINDS: Readonly<Record<string, true>> = { slicerCache: true, timelineCache: true };
const VIEW_KINDS: Readonly<Record<string, true>> = { slicer: true, timeline: true };

const utf8 = new TextEncoder();

function relationship_kind(type: string): string {
  return type.slice(type.lastIndexOf("/") + 1);
}

/** What a cache filters, read from its part. */
interface Cache {
  readonly root: XmlElement;
  /** The cache name that views refer to, as written. */
  readonly name: string;
  readonly kind: ListKind;
  /** `tableSlicerCache` of a table slicer. */
  readonly table?: XmlElement;
  /** `pivotTable` elements of a PivotTable slicer or a timeline, in document order. */
  readonly pivots: readonly XmlElement[];
}

function read_cache(root: XmlElement): Cache | undefined {
  const name = xmlAttribute(root, "name");
  const timeline = xmlLocalName(root.name) === "timelineCacheDefinition";
  if (name === undefined || (!timeline && xmlLocalName(root.name) !== "slicerCacheDefinition")) {
    return undefined;
  }
  const table = timeline ? undefined : xmlDescendants(root, "tableSlicerCache").next().value;
  const pivots = [...xmlDescendants(root, "pivotTable")];
  if (table ? pivots.length > 0 : pivots.length === 0) return undefined;
  return {
    root,
    name,
    kind: timeline ? "timeline" : table ? "table" : "pivot",
    ...(table ? { table } : {}),
    pivots,
  };
}

/** The views of a slicers or timelines part: each view's name and the name of its cache. */
function read_views(root: XmlElement): { readonly name: string; readonly cache: string }[] {
  return root.children.flatMap((view) => {
    const name = xmlAttribute(view, "name");
    const cache = xmlAttribute(view, "cache");
    return name === undefined || cache === undefined ? [] : [{ name, cache }];
  });
}

function xml_bytes(root: XmlElement): Uint8Array {
  return utf8.encode(XML_DECLARATION + elementXml(root));
}

/** `root` with only the children `keep` accepts, or undefined when it keeps them all. */
function filtered(root: XmlElement, keep: (child: XmlElement) => boolean): Uint8Array | undefined {
  const children = root.children.filter(keep);
  return children.length === root.children.length ? undefined : xml_bytes({ ...root, children });
}

/** The view a drawing anchor shows as a slicer or timeline shape, if it shows one. */
function anchor_view(anchor: XmlElement): string | undefined {
  const shape =
    xmlDescendants(anchor, "slicer").next().value ??
    xmlDescendants(anchor, "timeslicer").next().value;
  return shape ? (xmlAttribute(shape, "name") ?? "") : undefined;
}

/** A drawing without the slicer and timeline shapes of views not in `shown`, or undefined. */
function without_shapes(drawing: XmlElement, shown: ReadonlySet<string>): Uint8Array | undefined {
  return filtered(drawing, (anchor) => {
    const view = anchor_view(anchor);
    return view === undefined || shown.has(view);
  });
}

function references(tag: string, ids: readonly string[]): string {
  return ids.map((id) => `<${tag} r:id="${escapeXml(id)}"/>`).join("");
}

type ListWriters = Readonly<Record<ListKind, (ids: readonly string[]) => string>>;

/** The workbook `<ext>` elements that list kept caches, as Excel writes them. */
const CACHE_EXTENSIONS: ListWriters = {
  pivot: (ids) =>
    `<ext uri="${CACHE_LISTS.pivot}" xmlns:x14="${X14_NS}"><x14:slicerCaches>${references("x14:slicerCache", ids)}</x14:slicerCaches></ext>`,
  table: (ids) =>
    `<ext uri="${CACHE_LISTS.table}" xmlns:x15="${X15_NS}"><x15:slicerCaches xmlns:x14="${X14_NS}">${references("x14:slicerCache", ids)}</x15:slicerCaches></ext>`,
  timeline: (ids) =>
    `<ext uri="${CACHE_LISTS.timeline}" xmlns:x15="${X15_NS}"><x15:timelineCacheRefs>${references("x15:timelineCacheRef", ids)}</x15:timelineCacheRefs></ext>`,
};

/** The worksheet `<ext>` elements that list kept view parts. */
const VIEW_EXTENSIONS: ListWriters = {
  pivot: (ids) =>
    `<ext uri="${VIEW_LISTS.pivot}" xmlns:x14="${X14_NS}"><x14:slicerList>${references("x14:slicer", ids)}</x14:slicerList></ext>`,
  table: (ids) =>
    `<ext uri="${VIEW_LISTS.table}" xmlns:x15="${X15_NS}"><x14:slicerList xmlns:x14="${X14_NS}">${references("x14:slicer", ids)}</x14:slicerList></ext>`,
  timeline: (ids) =>
    `<ext uri="${VIEW_LISTS.timeline}" xmlns:x15="${X15_NS}"><x15:timelineRefs>${references("x15:timelineRef", ids)}</x15:timelineRefs></ext>`,
};

/** The ids of those of `graphs` that `kinds` gives a list, by list. */
function listed_ids(
  kinds: ReadonlyMap<XlsxSourceGraph, ListKind>,
  graphs: readonly XlsxSourceGraph[],
  ids: readonly string[],
): SlicerLists {
  const lists: Partial<Record<ListKind, string[]>> = {};
  for (const [index, graph] of graphs.entries()) {
    const kind = kinds.get(graph);
    if (kind !== undefined) (lists[kind] ??= []).push(ids[index] ?? "");
  }
  return lists;
}

/**
 * One `<ext>` per list that some of `lists` fill, the workbook's lists of
 * caches or a worksheet's lists of view parts, in Excel's order: Excel
 * repairs a workbook that lists table slicer caches before PivotTable ones.
 * Kept and newly written slicers share each list.
 */
export function slicerListExtensions(
  scope: "workbook" | "sheet",
  lists: readonly (SlicerLists | undefined)[],
): string[] {
  const writers = scope === "workbook" ? CACHE_EXTENSIONS : VIEW_EXTENSIONS;
  return LIST_ORDER.flatMap((kind) => {
    const listed = lists.flatMap((entry) => entry?.[kind] ?? []);
    return listed.length === 0 ? [] : [writers[kind](listed)];
  });
}

/** The ext URI, upper-cased, that lists each slicer and timeline cache relationship of the workbook. */
function listed_caches(workbook: XmlElement): Map<string, string> {
  const lists = new Map<string, string>();
  for (const extension of xmlChildren(xmlChild(workbook, "extLst") ?? workbook, "ext")) {
    const uri = xmlAttribute(extension, "uri")?.toUpperCase();
    if (uri === undefined) continue;
    for (const tag of ["slicerCache", "timelineCacheRef"]) {
      for (const reference of xmlDescendants(extension, tag)) {
        const id = xmlAttribute(reference, "id");
        if (id !== undefined) lists.set(id, uri);
      }
    }
  }
  return lists;
}

function find_table(snapshot: WorkbookSnapshot, id: string | undefined): WorkbookTable | undefined {
  for (const sheet of snapshot.sheets) {
    const table = sheet.tables?.find((candidate) => candidate.id === id);
    if (table) return table;
  }
  return undefined;
}

/** A relationship that starts a kept graph, as preservation finds it. */
export interface SlicerRoot {
  readonly owner: XlsxSourceGraph["owner"];
  readonly sheetId?: string;
  readonly relationship: OpcRelationship;
}

export interface SlicerCapture {
  /** Tables, columns and sheets that each kept cache names, by cache part. */
  readonly links: ReadonlyMap<string, XlsxSourceLinks>;
  /** Targets of the cache and view graphs that are not kept. */
  readonly dropped: ReadonlySet<string>;
  /** View parts without dropped views, and drawings without their shapes. */
  readonly replacements: ReadonlyMap<string, Uint8Array>;
}

/**
 * Decide on import which slicer and timeline graphs to keep. `modelled` lists
 * the PivotTable parts Sheetwrite writes anew; a slicer over one is dropped.
 * `replacements` holds drawings that the chart reader already rewrote.
 */
export async function captureSlicers(
  packageFile: OpcPackage,
  workbook: { readonly part: string; readonly root: XmlElement },
  roots: readonly SlicerRoot[],
  snapshot: WorkbookSnapshot,
  modelled: ReadonlySet<string>,
  replacements: ReadonlyMap<string, Uint8Array>,
  context: XlsxCodecContext,
): Promise<SlicerCapture | undefined> {
  const kind_of = (root: SlicerRoot) => relationship_kind(root.relationship.type);
  const cache_roots = roots.filter(
    (root) => root.owner === "workbook" && CACHE_KINDS[kind_of(root)] === true,
  );
  const view_roots = roots.filter(
    (root) => root.owner === "sheet" && VIEW_KINDS[kind_of(root)] === true,
  );
  if (cache_roots.length === 0 && view_roots.length === 0) return undefined;

  const parsed = new Map<string, XmlElement | undefined>();
  const read = async (part: string, bytes?: Uint8Array): Promise<XmlElement | undefined> => {
    if (parsed.has(part) && bytes === undefined) return parsed.get(part);
    let root: XmlElement | undefined;
    try {
      root = parseXml(bytes ?? (await packageFile.readBytes(part)), part, context);
    } catch (error) {
      // An unreadable part drops only its own graph.
      if (isAbort(context, error) || !(error instanceof Error)) throw error;
    }
    parsed.set(part, root);
    return root;
  };
  const warn = (part: string, message: string, sheet?: string) =>
    emitWarning(context, {
      code: "unsupported-feature",
      message,
      part,
      ...(sheet === undefined ? {} : { sheet }),
    });

  // Excel's sheet numbers (`tabId`), and the workbook tables by Excel's table id.
  const sheet_ids = new Map(snapshot.sheets.map((sheet) => [sheet.name, sheet.id]));
  const tabs = new Map<string, { id: SheetId; part: string }>();
  for (const declaration of xmlChildren(
    xmlChild(workbook.root, "sheets") ?? workbook.root,
    "sheet",
  )) {
    const id = sheet_ids.get(decodeXstring(xmlAttribute(declaration, "name") ?? ""));
    const tab = xmlAttribute(declaration, "sheetId");
    const relationship = xmlAttribute(declaration, "id");
    if (id === undefined || tab === undefined || relationship === undefined) continue;
    tabs.set(tab, { id, part: packageFile.relationship(workbook.part, relationship).target });
  }
  let native_tables: Map<string, { table: WorkbookTable; columns: string[] }> | undefined;
  const table_of = async (native_id: string) => {
    if (!native_tables) {
      native_tables = new Map();
      const tables = snapshot.sheets.flatMap((sheet) => sheet.tables ?? []);
      for (const { part } of tabs.values()) {
        for (const relationship of packageFile.relationships(part)) {
          if (relationship.external || relationship_kind(relationship.type) !== "table") continue;
          const root = await read(relationship.target);
          const name = root && (xmlAttribute(root, "displayName") ?? xmlAttribute(root, "name"));
          const table =
            name === undefined
              ? undefined
              : tables.find(
                  (candidate) =>
                    workbookTableNameKey(candidate.name) ===
                    workbookTableNameKey(decodeXstring(name)),
                );
          if (!root || !table) continue;
          const columns = xmlChildren(xmlChild(root, "tableColumns") ?? root, "tableColumn").map(
            (column) => xmlAttribute(column, "id") ?? "",
          );
          native_tables.set(xmlAttribute(root, "id") ?? "", { table, columns });
        }
      }
    }
    return native_tables.get(native_id);
  };

  const links = new Map<string, XlsxSourceLinks>();
  const dropped = new Set<string>();
  /** Kept caches by name, with their part and kind. */
  const kept = new Map<string, { target: string; kind: ListKind }>();
  /** Why each dropped cache was dropped, with its part, by name. */
  const problems = new Map<string, { problem: string; target: string }>();
  const lists = listed_caches(workbook.root);
  for (const root of cache_roots) {
    const target = root.relationship.target;
    const part = await read(target);
    const cache = part && read_cache(part);
    if (!cache) {
      dropped.add(target);
      warn(target, `Excel slicer or timeline cache ${target} was dropped: it cannot be read`);
      continue;
    }

    let problem: string | undefined;
    let link: XlsxSourceLinks | undefined;
    if (lists.get(root.relationship.id) !== CACHE_LISTS[cache.kind].toUpperCase()) {
      problem = "the workbook does not list its cache where Excel lists that kind";
    } else if (cache.table) {
      const native = await table_of(xmlAttribute(cache.table, "tableId") ?? "");
      const index = native?.columns.indexOf(xmlAttribute(cache.table, "column") ?? "") ?? -1;
      const column = native?.table.columns[index];
      if (!native || !column) problem = "the table column it lists was not imported";
      else link = { table: native.table.id, columns: [column.id] };
    } else {
      const sheets: SheetId[] = [];
      for (const pivot of cache.pivots) {
        const name = xmlAttribute(pivot, "name");
        const sheet = tabs.get(xmlAttribute(pivot, "tabId") ?? "")?.id;
        let match: SlicerRoot | undefined;
        for (const candidate of roots) {
          if (
            candidate.owner !== "sheet" ||
            candidate.sheetId !== sheet ||
            kind_of(candidate) !== "pivotTable"
          ) {
            continue;
          }
          const definition = await read(candidate.relationship.target);
          if (definition && xmlAttribute(definition, "name") === name) {
            match = candidate;
            break;
          }
        }
        const label = `PivotTable "${decodeXstring(name ?? "")}"`;
        if (!match || sheet === undefined) problem = `the ${label} it filters is missing`;
        else if (modelled.has(match.relationship.target)) {
          problem = `it filters ${label}, which Sheetwrite writes anew, and its slicer or timeline could not be read with it`;
        }
        if (problem || sheet === undefined) break;
        sheets.push(sheet);
      }
      link = { sheets };
    }
    if (problem) {
      dropped.add(target);
      problems.set(cache.name, { problem, target });
    } else {
      kept.set(cache.name, { target, kind: cache.kind });
      if (link) links.set(target, link);
    }
  }

  const output = new Map<string, Uint8Array>();
  const shown = new Map<string | undefined, Set<string>>();
  const viewed = new Set<string>();
  const reported = new Set<string>();
  for (const root of view_roots) {
    const target = root.relationship.target;
    const owner = snapshot.sheets.find((candidate) => candidate.id === root.sheetId);
    const sheet = owner?.name;
    const noun = kind_of(root) === "timeline" ? "timeline" : "slicer";
    // The pivot reader already read these as the sheet's live slicers, which
    // export writes again; only their source parts go.
    const live = new Set(
      owner?.kind === "dashboard"
        ? []
        : (owner?.slicers ?? [])
            .filter((slicer) => slicer.kind === noun)
            .map((slicer) => slicer.name),
    );
    const part = await read(target);
    const views = part ? read_views(part) : [];
    const keep = views.filter((view) => kept.has(view.cache));
    for (const view of views) {
      if (kept.has(view.cache)) continue;
      reported.add(view.cache);
      if (live.has(decodeXstring(view.name))) continue;
      warn(
        target,
        `Excel ${noun} "${decodeXstring(view.name)}" was dropped: ${problems.get(view.cache)?.problem ?? "its cache is missing"}`,
        sheet,
      );
    }
    const kinds = new Set(keep.map((view) => kept.get(view.cache)?.kind));
    if (keep.length === 0 || kinds.size !== 1) {
      dropped.add(target);
      if (keep.length > 0) {
        warn(
          target,
          `Excel slicers in ${target} were dropped: they mix table and PivotTable slicers`,
          sheet,
        );
      }
      continue;
    }
    const names = new Set(keep.map((view) => view.name));
    const without = part && filtered(part, (view) => names.has(xmlAttribute(view, "name") ?? ""));
    if (without) output.set(target, without);
    const sheet_shown = shown.get(root.sheetId) ?? new Set<string>();
    for (const view of keep) {
      sheet_shown.add(view.name);
      viewed.add(view.cache);
    }
    shown.set(root.sheetId, sheet_shown);
  }
  for (const [name, cache] of kept) {
    if (viewed.has(name)) continue;
    dropped.add(cache.target);
    links.delete(cache.target);
    warn(
      cache.target,
      `Excel slicer cache "${decodeXstring(name)}" was dropped: no kept slicer shows it`,
    );
  }
  for (const [name, { problem, target }] of problems) {
    if (!reported.has(name)) {
      warn(target, `Excel slicer cache "${decodeXstring(name)}" was dropped: ${problem}`);
    }
  }

  // The drawing of each sheet with views loses the shapes of the views not kept.
  for (const root of roots) {
    if (root.owner !== "sheet" || kind_of(root) !== "drawing") continue;
    if (!view_roots.some((view) => view.sheetId === root.sheetId)) continue;
    const target = root.relationship.target;
    const drawing = await read(target, replacements.get(target));
    const without = drawing && without_shapes(drawing, shown.get(root.sheetId) ?? new Set());
    if (without) output.set(target, without);
  }

  return { links, dropped, replacements: output };
}

/** Excel's numbers in the written workbook. */
interface WrittenNumbers {
  /** `sheetId` (the `tabId` of a PivotTable reference) of a written sheet. */
  sheet(id: SheetId): number | undefined;
  /** `id` of a written table part. */
  table(id: string): number | undefined;
}

export interface SlicerWrite {
  /** Kept graphs that this save drops, with the reason. */
  readonly dropped: ReadonlyMap<XlsxSourceGraph, string>;
  /** View parts without dropped views, and drawings without their shapes. */
  readonly rewritten: ReadonlyMap<string, Uint8Array>;
  /** The names of the kept caches, lower-cased, which new caches avoid. */
  readonly cacheNames: ReadonlySet<string>;
  /** The relationship ids of the caches of `graphs`, related by `ids`, by the workbook list that names them. */
  workbookLists(graphs: readonly XlsxSourceGraph[], ids: readonly string[]): SlicerLists;
  /** The relationship ids of the view parts of `graphs`, related by `ids`, by the worksheet list that names them. */
  sheetLists(graphs: readonly XlsxSourceGraph[], ids: readonly string[]): SlicerLists;
  /** Cache parts whose table, column or sheet numbers differ in the written workbook. */
  renumbered(numbers: WrittenNumbers): Map<string, Uint8Array>;
}

/**
 * Check on save that what each kept cache filters is still kept, drop the
 * views of dropped caches and their shapes. `read` parses a kept part.
 */
export function keepSlicers(
  graphs: readonly XlsxSourceGraph[],
  read: (part: string) => XmlElement | undefined,
  snapshot: WorkbookSnapshot,
): SlicerWrite | undefined {
  const kind_of = (graph: XlsxSourceGraph) => relationship_kind(graph.type);
  const cache_graphs = graphs.filter(
    (graph) => graph.owner === "workbook" && CACHE_KINDS[kind_of(graph)] === true,
  );
  const view_graphs = graphs.filter(
    (graph) => graph.owner === "sheet" && VIEW_KINDS[kind_of(graph)] === true,
  );
  if (cache_graphs.length === 0 && view_graphs.length === 0) return undefined;

  const dropped = new Map<XlsxSourceGraph, string>();
  const caches = new Map<string, { graph: XlsxSourceGraph; cache: Cache }>();
  for (const graph of cache_graphs) {
    const part = read(graph.target);
    const cache = part && read_cache(part);
    let problem: string | undefined;
    if (!cache) problem = "it cannot be read";
    else if (cache.table) {
      const table = find_table(snapshot, graph.links?.table);
      if (!table?.columns.some((column) => column.id === graph.links?.columns?.[0])) {
        problem = "the table column it lists was removed";
      }
    } else if (
      graph.links?.sheets?.length !== cache.pivots.length ||
      cache.pivots.some((pivot, index) => {
        const sheet = graph.links?.sheets?.[index];
        const name = xmlAttribute(pivot, "name");
        return !graphs.some((candidate) => {
          if (
            candidate.owner !== "sheet" ||
            candidate.sheetId !== sheet ||
            kind_of(candidate) !== "pivotTable"
          ) {
            return false;
          }
          const definition = read(candidate.target);
          return definition !== undefined && xmlAttribute(definition, "name") === name;
        });
      })
    ) {
      problem = "a PivotTable it filters was dropped";
    }
    if (problem || !cache) dropped.set(graph, problem ?? "it cannot be read");
    else caches.set(cache.name, { graph, cache });
  }

  const rewritten = new Map<string, Uint8Array>();
  const view_kinds = new Map<XlsxSourceGraph, ListKind>();
  const shown = new Map<string | undefined, Set<string>>();
  const changed = new Set<string | undefined>();
  const viewed = new Set<string>();
  for (const graph of view_graphs) {
    const part = read(graph.target);
    const views = part ? read_views(part) : [];
    const keep = views.filter((view) => caches.has(view.cache));
    const kinds = new Set(keep.map((view) => caches.get(view.cache)?.cache.kind));
    const drawing = graphs.some(
      (candidate) =>
        candidate.owner === "sheet" &&
        candidate.sheetId === graph.sheetId &&
        kind_of(candidate) === "drawing",
    );
    if (keep.length < views.length) changed.add(graph.sheetId);
    const kind = kinds.values().next().value;
    if (!drawing || keep.length === 0 || kinds.size !== 1 || kind === undefined) {
      dropped.set(
        graph,
        drawing ? "the caches of its views were dropped" : "the drawing that shows it was dropped",
      );
      changed.add(graph.sheetId);
      continue;
    }
    const names = new Set(keep.map((view) => view.name));
    const without = part && filtered(part, (view) => names.has(xmlAttribute(view, "name") ?? ""));
    if (without) rewritten.set(graph.target, without);
    view_kinds.set(graph, kind);
    const sheet_shown = shown.get(graph.sheetId) ?? new Set<string>();
    for (const view of keep) {
      sheet_shown.add(view.name);
      viewed.add(view.cache);
    }
    shown.set(graph.sheetId, sheet_shown);
  }
  for (const [name, { graph }] of caches) {
    if (viewed.has(name)) continue;
    dropped.set(graph, "no kept view shows it");
    caches.delete(name);
  }
  for (const graph of graphs) {
    if (graph.owner !== "sheet" || kind_of(graph) !== "drawing" || !changed.has(graph.sheetId)) {
      continue;
    }
    const drawing = read(graph.target);
    const without = drawing && without_shapes(drawing, shown.get(graph.sheetId) ?? new Set());
    if (without) rewritten.set(graph.target, without);
  }

  const cache_kinds = new Map([...caches.values()].map(({ graph, cache }) => [graph, cache.kind]));
  return {
    dropped,
    rewritten,
    cacheNames: new Set([...caches.keys()].map((name) => decodeXstring(name).toLowerCase())),
    workbookLists: (owned, ids) => listed_ids(cache_kinds, owned, ids),
    sheetLists: (owned, ids) => listed_ids(view_kinds, owned, ids),
    renumbered(numbers) {
      const parts = new Map<string, Uint8Array>();
      for (const { graph, cache } of caches.values()) {
        const links = graph.links;
        const table = find_table(snapshot, links?.table);
        const column = table?.columns.findIndex((entry) => entry.id === links?.columns?.[0]) ?? -1;
        const updated = withXmlAttributes(
          cache.root,
          (element): Record<string, string> | undefined => {
            if (element === cache.table && table) {
              return {
                tableId: String(numbers.table(table.id) ?? 0),
                column: String(column + 1),
              };
            }
            const index = cache.pivots.indexOf(element);
            const sheet = links?.sheets?.[index];
            return index < 0 || sheet === undefined
              ? undefined
              : { tabId: String(numbers.sheet(sheet) ?? 0) };
          },
        );
        if (updated !== cache.root) parts.set(graph.target, xml_bytes(updated));
      }
      return parts;
    },
  };
}
