import type {
  CellStyle,
  PivotDefinition,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
  WorkbookTable,
  XlsxWorkbookExportContext,
} from "@sheetwrite/core";
import {
  cellA1,
  colToA1,
  DEFAULT_MAX_CHANGE,
  DEFAULT_MAX_ITERATIONS,
  PageTurns,
  sheetNameKey,
  validateSheetName,
  type XlsxCellToWrite,
  XlsxFile,
  xlsxFileExcess,
  XlsxResourceError,
  type XlsxRelationship,
  type XlsxStoreCells,
} from "@sheetwrite/core/codec";

import type { PivotChartData, writeCharts } from "./chart-write.js";
import { staticDashboard, warnStaticDashboards } from "./dashboard.js";
import type { DrawingObject } from "./drawing-write.js";
import {
  EXTERNAL_LINK_CONTENT,
  EXTERNAL_LINK_REL,
  ExternalLinkExport,
  externalLinkPartXml,
} from "./external-links.js";
import { META_MARKER, META_STEM, sheetPrintName } from "./format.js";
import { exportWorkbookFormulas, formulaSpelling } from "./formula.js";
import type { ModelPivotParts } from "./model/model-pivot.js";
import {
  type ContentTypeOverride,
  keptRelationships,
  RelationshipNames,
  relationshipSourcePart,
  relationshipsPart,
  relationshipTypeMatches,
} from "./opc.js";
import { PictureParts } from "./picture-write.js";
import { prepareSlicers, slicerFields } from "./pivot-slicers.js";
import { preparePivots } from "./pivot.js";
import type { QueryConnection } from "./query-connection.js";
import { QUERY_TABLE_CONTENT, type QueryTableBinding } from "./query-table.js";
import {
  assertResource,
  boundedErrorText,
  checkAbort,
  emitWarning,
  validateExportSnapshot,
  warnRepairs,
  type XlsxCodecContext,
} from "./resources.js";
import { type SlicerLists, slicerListExtensions } from "./slicers.js";
import { StylesRegistry } from "./styles.js";
import { THEME_CONTENT, THEME_PART, THEME_REL, themeXml } from "./theme-xml.js";
import { cellsShownOtherwise, plainCells, quotedSheet, sheetRows } from "./writer-cells.js";
import { describeSheet, type SheetDescription } from "./writer-sheet.js";
import { encodeXstring, escapeXml, XmlBuffer } from "./xml.js";
import { concat, partBytes, writtenBytes, type ZipPart } from "./zip.js";

const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder();
const COMMENTS_CONTENT = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const VML_CONTENT = "application/vnd.openxmlformats-officedocument.vmlDrawing";
const TABLE_CONTENT = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const META_CHUNK = 30_000;
/** The most bytes that a stream gives at once. */
const CHUNK_BYTES = 64 * 1024;
/** Cells of a sheet without a store that go to the engine at once. */
const PLAIN_GROUP_CELLS = 4096;

export interface AbsoluteCell {
  readonly row: number;
  readonly col: number;
  readonly source: SnapshotCell;
}

export type ExtraRelationship = {
  readonly type: string;
  readonly target: string;
  readonly external?: boolean;
};

export type WorkbookWriteHookResolver = (
  validated: WorkbookSnapshot,
  content: XlsxWorkbookExportContext,
) => WorkbookWriteHook | undefined;

export interface WorkbookWriteHook {
  /** The kept parts' names, lower-cased, which new parts must not take. */
  readonly keptPartNames?: ReadonlySet<string>;
  readonly rootRelationships?: readonly ExtraRelationship[];
  readonly workbookRelationships?: readonly ExtraRelationship[];
  readonly contentTypeOverrides?: readonly ContentTypeOverride[];
  readonly contentTypeDefaults?: readonly { extension: string; contentType: string }[];
  /** Books of the kept external link parts, in the order formulas number them. */
  readonly externalBooks?: readonly string[];
  /** The names of the kept slicer and timeline caches, lower-cased, which new caches avoid. */
  readonly slicerCacheNames?: ReadonlySet<string>;
  /** Whole `<definedName>` elements the hook adds, such as the data model's `_xlcn.` names. */
  readonly definedNames?: readonly string[];
  /** Whole `<ext>` elements the hook adds to the workbook `<extLst>`, after the slicer lists. */
  readonly workbookExtensions?: readonly string[];
  /** Whether the hook writes back Excel's data model as the file had it, so no model is built. */
  readonly keptDataModel?: boolean;
  /**
   * The native parts of a pivot over the data model, when the hook writes the
   * model: undefined for other pivots, a reason when the pivot stays in metadata.
   */
  modelPivot?(pivot: PivotDefinition): ModelPivotParts | string | undefined;
  /** A cell formula, on the named sheet, as the hook's model pivots need it spelled. */
  modelFormula?(formula: string, sheet: string): string;
  /**
   * `<pivotCache>` and `<externalReference>` elements for `workbookRelationships`,
   * which the writer wraps in `<pivotCaches>` and `<externalReferences>`, and
   * the slicer caches it lists in the workbook `<extLst>`.
   */
  workbookXml?(ids: readonly string[]): {
    pivotCaches?: readonly string[];
    externalReferences?: readonly string[];
    slicerLists?: SlicerLists;
  };
  /** Called for every written sheet; `firstTableId` is the part id of its first table. */
  sheet?(
    sheet: SheetSnapshot,
    part: { sheetNumber: number; name: string; firstTableId: number },
  ):
    | {
        relationships?: readonly ExtraRelationship[];
        beforeLegacyDrawing?(ids: readonly string[]): string;
        /** The slicer and timeline parts the worksheet `<extLst>` lists. */
        slicerLists?(ids: readonly string[]): SlicerLists;
      }
    | undefined;
  cellRows?(sheet: SheetSnapshot): Iterable<{ row: number; cells: readonly AbsoluteCell[] }>;
  /**
   * Add pictures, charts and slicer shapes to the sheet's kept drawing and
   * return true. A worksheet has at most one `<drawing>`, so they join a kept
   * drawing instead of a new one.
   */
  appendDrawingObjects?(sheet: SheetSnapshot, objects: readonly DrawingObject[]): boolean;
  parts?(): Iterable<ZipPart>;
  /** Connection of the saved query that fills `table`, if it is written as a query table. */
  queryTable?(table: WorkbookTable): QueryTableBinding | undefined;
  /**
   * The saved queries that fill output tables, when the data model writes
   * `connections.xml` and so their connections; their tables bind through
   * the model's hook.
   */
  readonly queryConnections?: readonly QueryConnection[];
}

function canonical_json_value(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonical_json_value);
  if (value === null || typeof value !== "object") return value;
  const output: Record<string, unknown> = {};
  for (const key of Object.keys(value).sort()) {
    output[key] = canonical_json_value(Reflect.get(value, key));
  }
  return output;
}

function has_exact_border_width(style: CellStyle | undefined): boolean {
  return Object.values(style?.border ?? {}).some(
    (border) => border.width !== undefined && border.width !== 1 && border.width !== 2,
  );
}

/** See `PivotWrite.keptOutputs`. */
type KeptOutputs = ReadonlyMap<string, NonNullable<PivotDefinition["savedOutput"]>>;

/**
 * Workbook metadata for the hidden sheet. The saved output of a native pivot
 * is left out: the worksheet holds it as the pivot's rendered cells.
 */
function metadata_snapshot(
  snapshot: WorkbookSnapshot,
  native_pivots: ReadonlySet<string>,
  kept_outputs: KeptOutputs,
): WorkbookSnapshot {
  // Pictures and their images are written as Excel's own parts, never twice.
  const { xlsxSource: _source, media: _media, ...workbook } = snapshot.workbook;
  return {
    ...snapshot,
    workbook,
    sheets: snapshot.sheets.map(({ pictures: _pictures, ...sheet }) => ({
      ...sheet,
      columns: sheet.columns.map((column) => ({ ...column })),
      ...(sheet.pivots
        ? {
            pivots: sheet.pivots.map((pivot) => {
              // The cells written for a kept pivot are its saved output, so
              // the reader can tell them from user values.
              const kept = kept_outputs.get(pivot.id);
              if (kept) return { ...pivot, savedOutput: kept };
              if (!pivot.savedOutput || !native_pivots.has(pivot.id)) return pivot;
              const { savedOutput: _saved, ...definition } = pivot;
              return definition;
            }),
          }
        : {}),
      cells: sheet.cells.flatMap((block) => {
        const preserved = block.cells
          .filter((cell) => has_exact_border_width(cell.style))
          .map((cell) => ({
            rowOffset: cell.rowOffset,
            colOffset: cell.colOffset,
            value: { kind: "literal", value: null } as const,
            style: structuredClone(cell.style),
          }));
        return preserved.length > 0 ? [{ ...block, cells: preserved }] : [];
      }),
    })),
  };
}

function metadata_sheet_name(snapshot: WorkbookSnapshot): string {
  const names = new Set(snapshot.sheets.map((sheet) => sheetNameKey(sheet.name)));
  let name = META_STEM;
  let suffix = 2;
  while (names.has(sheetNameKey(name))) {
    name = `${META_STEM.slice(0, 27)}_${suffix++}`;
  }
  return name;
}

function validate_names(snapshot: WorkbookSnapshot): void {
  const names: string[] = [];
  for (const sheet of snapshot.sheets) {
    const validated = validateSheetName(sheet.name, names);
    // A History sheet came from a file or an added sheet; only a rename refuses the name.
    if (!validated.ok && validated.code !== "reserved") {
      const prefix =
        validated.code === "duplicate"
          ? "duplicate case-insensitive XLSX sheet name"
          : "invalid XLSX sheet name";
      throw new RangeError(
        boundedErrorText(`Sheetwrite: ${prefix}: ${sheet.name} (${validated.code})`),
      );
    }
    if (validated.name !== sheet.name) {
      throw new RangeError(
        boundedErrorText(`Sheetwrite: non-canonical NFC XLSX sheet name: ${sheet.name}`),
      );
    }
    names.push(validated.name);
  }
  if (
    snapshot.sheets.every(
      (sheet) => sheet.visibility === "hidden" || sheet.visibility === "veryHidden",
    )
  ) {
    throw new RangeError("Sheetwrite: XLSX export requires at least one visible worksheet");
  }
}

function preflight_snapshot(snapshot: WorkbookSnapshot, context: XlsxCodecContext): void {
  assertResource(context, "maxSheets", snapshot.sheets.length);
  let cells = 0;
  let merges = 0;
  for (const sheet of snapshot.sheets) {
    assertResource(context, "maxRowsPerSheet", sheet.rowCount);
    assertResource(context, "maxColumnsPerSheet", sheet.columns.length);
    merges += sheet.merges?.length ?? 0;
    assertResource(context, "maxMerges", merges);
    for (const block of sheet.cells) {
      cells += block.cells.length;
      assertResource(context, "maxCells", cells);
    }
  }
}

/** The rows of the hidden sheet that keeps what Excel's own parts can't. */
function metadata_texts(
  snapshot: WorkbookSnapshot,
  native_pivots: ReadonlySet<string>,
  kept_outputs: KeptOutputs,
): string[] {
  const json = JSON.stringify(
    canonical_json_value(metadata_snapshot(snapshot, native_pivots, kept_outputs)),
  );
  const chunks = [META_MARKER];
  let chunk_parts: string[] = [];
  let chunk_bytes = 0;
  for (const character of json) {
    const encoded = encodeXstring(character);
    const code_unit = character.charCodeAt(0);
    const bytes =
      encoded.length !== character.length
        ? encoded.length
        : character.length === 2
          ? 4
          : code_unit <= 0x7f
            ? 1
            : code_unit <= 0x7ff
              ? 2
              : 3;
    if (chunk_bytes + bytes > META_CHUNK && chunk_parts.length > 0) {
      chunks.push(chunk_parts.join(""));
      chunk_parts = [];
      chunk_bytes = 0;
    }
    chunk_parts.push(character);
    chunk_bytes += bytes;
  }
  if (chunk_parts.length > 0) chunks.push(chunk_parts.join(""));
  return chunks;
}

function workbook_views(
  snapshot: WorkbookSnapshot,
  ordered: readonly SheetSnapshot[],
  context: XlsxCodecContext,
): string {
  const requested_active = ordered.findIndex((sheet) => sheet.id === snapshot.workbook.activeSheet);
  const active_sheet = ordered[requested_active];
  const active_tab =
    active_sheet?.visibility === "hidden" || active_sheet?.visibility === "veryHidden"
      ? ordered.findIndex(
          (sheet) => sheet.visibility !== "hidden" && sheet.visibility !== "veryHidden",
        )
      : Math.max(0, requested_active);
  if (active_tab !== requested_active) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "A hidden active sheet was preserved, but native Excel activation moved to the first visible sheet",
      sheet: active_sheet?.name,
    });
  }
  return `<bookViews><workbookView activeTab="${active_tab}"/></bookViews>`;
}

function defined_names(
  snapshot: WorkbookSnapshot,
  ordered: readonly SheetSnapshot[],
  context: XlsxCodecContext,
  /**
   * Whole `<definedName>` elements the codec writes itself: those of the
   * slicer and timeline caches, the hidden name of each query table's range,
   * and the hidden `_xlcn.` name of each data model table.
   */
  codec_names: readonly string[],
): string {
  const xml = new XmlBuffer(context);
  for (const name of codec_names) xml.append(name);
  for (const named of snapshot.workbook.namedRanges ?? []) {
    const scope_index =
      named.scope === undefined
        ? undefined
        : ordered.findIndex((candidate) => candidate.id === named.scope);
    let source: string;
    if (named.range === undefined) {
      source = formulaSpelling(context.formulas, named.formula).replace(/^=/, "");
      source = context.externalFormula?.(source) ?? source;
    } else {
      const range = named.range;
      const sheet = snapshot.sheets.find((candidate) => candidate.id === range.sheet);
      if (sheet === undefined) continue;
      source = `${quotedSheet(sheet.name)}!$${colToA1(range.start.col)}$${range.start.row + 1}:$${colToA1(range.end.col)}$${range.end.row + 1}`;
    }
    // A sheet's Print_Area and Print_Titles are Excel's built-in `_xlnm.` names.
    const scoped = scope_index !== undefined && scope_index >= 0;
    const print_name = scoped ? sheetPrintName(named.name) : undefined;
    const xlsx_name = print_name === undefined ? named.name : `_xlnm.${print_name}`;
    xml.append(
      `<definedName name="${escapeXml(encodeXstring(xlsx_name))}"${scoped ? ` localSheetId="${scope_index}"` : ""}>${escapeXml(encodeXstring(source))}</definedName>`,
    );
  }
  // Excel names each worksheet AutoFilter's range `_xlnm._FilterDatabase`.
  for (const [index, sheet] of ordered.entries()) {
    const range = sheet.autoFilter?.range;
    if (!range) continue;
    const source = `${quotedSheet(sheet.name)}!$${colToA1(range.start.col)}$${range.start.row + 1}:$${colToA1(range.end.col)}$${range.end.row + 1}`;
    xml.append(
      `<definedName name="_xlnm._FilterDatabase" localSheetId="${index}" hidden="1">${escapeXml(encodeXstring(source))}</definedName>`,
    );
  }
  return xml.text();
}

/**
 * `<calcPr>` iteration attributes. Limits are written even while iteration is
 * off so a later "Enable iterative calculation" in Excel keeps them; default
 * workbooks write none, which Excel reads as the same defaults.
 */
function iteration_attributes(snapshot: WorkbookSnapshot): string {
  const calculation = snapshot.workbook.calculation;
  if (
    !calculation ||
    (!calculation.iterate &&
      calculation.maxIterations === DEFAULT_MAX_ITERATIONS &&
      calculation.maxChange === DEFAULT_MAX_CHANGE)
  ) {
    return "";
  }
  return `${calculation.iterate ? ' iterate="1"' : ""} iterateCount="${calculation.maxIterations}" iterateDelta="${calculation.maxChange}"`;
}

/**
 * The charts over pivots of worksheet `sheet`, each with the output of its
 * pivot at the pivot's anchor, on the pivot's own sheet: the cells written for
 * a pivot kept in metadata, or the cells Excel lays out when it refreshes a
 * native pivot.
 */
function worksheet_pivot_charts(
  { sheets }: WorkbookSnapshot,
  sheet: SheetSnapshot,
  content: XlsxWorkbookExportContext,
  native_ids: ReadonlySet<string> | undefined,
): ReadonlyMap<string, PivotChartData> | undefined {
  const views = content.pivotCharts?.get(sheet.id);
  if (views === undefined) return undefined;

  const charts = new Map<string, PivotChartData>();
  for (const [id, view] of views) {
    const holds_pivot = (pivot: { readonly id: string }) => pivot.id === view.chart.pivot;
    const owner = sheets.find((candidate) => candidate.pivots?.some(holds_pivot));
    const pivot = owner?.pivots?.find(holds_pivot);
    const output = content.pivotOutputs
      ?.find((entry) => entry.sheet === owner?.id)
      ?.items.find((item) => item.id === pivot?.id);
    if (owner === undefined || pivot === undefined || output === undefined) {
      charts.set(id, { view });
      continue;
    }

    const native = native_ids?.has(pivot.id) === true;
    const { rowLines: rows, columnLines: columns } = output;
    const lines = rows &&
      columns && {
        headerRows: output.headerRows ?? 0,
        labelCols: output.labelCols ?? 0,
        rows,
        columns,
      };
    const cells = {
      cells: output.cells,
      origin: pivot.anchor,
      sheet: owner.id,
      ...(native ? { pivotTable: pivot.name } : {}),
      ...(lines ? { lines } : {}),
    };
    charts.set(id, { view, cells });
  }
  return charts;
}

/**
 * The chart writer when the export writes a chart: one on a worksheet, or one
 * on a dashboard written as a worksheet. It loads only then, so exporting a
 * workbook without charts never loads the chart code.
 */
async function load_chart_writer(
  snapshot: WorkbookSnapshot,
  content: XlsxWorkbookExportContext | undefined,
): Promise<typeof writeCharts | undefined> {
  const has_charts =
    snapshot.sheets.some((sheet) => (sheet.charts?.length ?? 0) > 0) ||
    content?.dashboards?.some((dashboard) =>
      dashboard.items.some((item) => item.chart !== undefined),
    ) === true;
  return has_charts ? (await import("./chart-write.js")).writeCharts : undefined;
}

/** How the cells of a sheet get into the file. */
interface SheetCells {
  readonly description: SheetDescription;
  write(file: XlsxFile): Generator<void, void>;
}

/** Parts around the sheets, and the relationships that belong to them. */
class PartList {
  readonly #types = new Map<string, string>();
  readonly #default_types = new Map([
    ["xml", "application/xml"],
    ["vml", VML_CONTENT],
  ]);
  readonly #parts: ZipPart[] = [];

  constructor(private readonly context: XlsxCodecContext) {}

  add(parts: Iterable<ZipPart>, overrides: readonly ContentTypeOverride[] = []): void {
    this.#parts.push(...parts);
    for (const { part, contentType: type } of overrides) this.#types.set(part, type);
  }

  addDefaults(defaults: readonly { extension: string; contentType: string }[] = []): void {
    for (const { extension, contentType: type } of defaults) {
      this.#default_types.set(extension.toLowerCase(), type);
    }
  }

  addOne(name: string, contentType: string, data: Uint8Array): void {
    this.add([{ name, data }], [{ part: name, contentType }]);
  }

  *write(file: XlsxFile): Generator<void, void> {
    const relationships = new Map<string, XlsxRelationship[]>();
    for (const part of this.#parts) {
      if (!part.name.endsWith(".rels")) continue;
      const source = relationshipSourcePart(part.name);
      const bytes = partBytes(part, this.context);
      relationships.set(source, keptRelationships(bytes, source, this.context));
    }

    for (const part of this.#parts) {
      if (part.name.endsWith(".rels")) continue;
      const extension = part.name.slice(part.name.lastIndexOf(".") + 1).toLowerCase();
      file.addPart({
        name: part.name,
        contentType:
          this.#types.get(part.name) ?? this.#default_types.get(extension) ?? "application/xml",
        data: writtenBytes(part, this.context),
        keptRelationships: relationships.get(part.name) ?? [],
      });
      yield;
    }
  }
}

/** `snapshot` after every check and repair, before anything reads its cells. */
export function checkedSnapshot(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): WorkbookSnapshot {
  preflight_snapshot(snapshot, context);
  if (snapshot.sheets.length === 0)
    throw new RangeError("Sheetwrite: XLSX export requires at least one sheet");
  validate_names(snapshot);
  const checked = validateExportSnapshot(snapshot, context);
  if (!checked.ok) {
    throw new TypeError(
      boundedErrorText(
        `Sheetwrite: invalid workbook snapshot: ${checked.errors[0]?.message ?? "unknown error"}`,
      ),
    );
  }
  warnRepairs(checked.repairs, snapshot, context);
  return checked.value;
}

function warn_of_lost_content(
  file: XlsxFile,
  sheets: readonly SheetSnapshot[],
  context: XlsxCodecContext,
): void {
  const names = new Map(sheets.map(({ id, name }) => [id, name]));
  for (const { sheet, row, col, kind, formula, reason } of file.lostContent()) {
    const place = { sheet: names.get(sheet), cell: cellA1(row, col) };
    if (kind === "refused") {
      emitWarning(context, {
        ...place,
        code: "formula-loss",
        message: `Formula ${formula} was written as its value because Excel refuses it (${reason})`,
      });
    } else if (kind === "live-data") {
      emitWarning(context, {
        ...place,
        code: "external-formula",
        message: "External-data formula was neutralized as inert text on export",
      });
    } else {
      emitWarning(context, {
        ...place,
        code: "unsupported-feature",
        message: "The error #GETTING_DATA was written as #N/A, because an XLSX file can't hold it",
      });
    }
  }
}

/** Writes the whole file, and stops after each short piece of work. */
function* write_workbook(
  file: XlsxFile,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  write_charts: typeof writeCharts | undefined,
  hook: WorkbookWriteHook | undefined,
  content: XlsxWorkbookExportContext,
): Generator<void, void> {
  const dashboards = content.dashboards ?? [];
  const links = new ExternalLinkExport(
    snapshot.workbook.externalLinks ?? [],
    hook?.externalBooks ?? [],
  );
  context.externalFormula = (formula) => links.fileFormula(formula);
  if (hook?.modelFormula) context.modelFormula = hook.modelFormula;
  const ordered = [...snapshot.sheets].sort((left, right) => left.order - right.order);
  if (ordered.some((sheet) => sheet.kind === "dashboard")) warnStaticDashboards(context);
  const styles = new StylesRegistry(context, snapshot.workbook.defaultFont);
  const pivots = preparePivots(snapshot, ordered, styles, context, {
    outputs: content.pivotOutputs,
    itemizedFields: slicerFields(ordered),
    ...(hook?.modelPivot
      ? { modelPivot: (pivot: PivotDefinition) => hook.modelPivot?.(pivot) }
      : {}),
  });
  const slicers = prepareSlicers(snapshot, ordered, pivots, hook?.slicerCacheNames, context);
  const pictures = new PictureParts(snapshot, hook?.keptPartNames ?? new Set(), context);
  const parts = new PartList(context);
  parts.addDefaults(hook?.contentTypeDefaults);

  let next_table_id = 1;
  const query_table_names: string[] = [];
  const query_table_name_keys = new Set(
    (snapshot.workbook.namedRanges ?? []).map(
      (named) => `${named.scope ?? ""}\n${named.name.toUpperCase()}`,
    ),
  );
  const add_sheet_parts = (sheet: SheetSnapshot, index: number, described: SheetDescription) => {
    if (described.comments && described.vml) {
      parts.addOne(`xl/comments${index + 1}.xml`, COMMENTS_CONTENT, described.comments);
      parts.addOne(`xl/drawings/vmlDrawing${index + 1}.vml`, VML_CONTENT, described.vml);
    }
    for (const { part, xml, queryTable: query_table } of described.tables) {
      parts.addOne(part, TABLE_CONTENT, xml);
      if (!query_table) continue;
      parts.add([{ name: relationshipsPart(part), data: query_table.rels }]);
      parts.addOne(query_table.part, QUERY_TABLE_CONTENT, query_table.xml);
      // Excel names each query table's range after its queryTable, hidden and scoped to the
      // sheet, and repairs a file whose query table lacks the name.
      const key = `${sheet.id}\n${query_table.name.toUpperCase()}`;
      if (query_table_name_keys.has(key)) continue;
      query_table_name_keys.add(key);
      const { start, end } = query_table.range;
      const source = `${quotedSheet(sheet.name)}!$${colToA1(start.col)}$${start.row + 1}:$${colToA1(end.col)}$${end.row + 1}`;
      query_table_names.push(
        `<definedName name="${escapeXml(query_table.name)}" localSheetId="${index}" hidden="1">${escapeXml(encodeXstring(source))}</definedName>`,
      );
    }
    next_table_id += described.tables.length;
    parts.add(described.chartParts, described.chartOverrides);
  };

  const cells_of = (
    sheet: SheetSnapshot,
    shown: SheetSnapshot,
    is_dashboard: boolean,
  ): SheetCells["write"] => {
    const hook_rows = hook?.cellRows?.(sheet);
    if (hook_rows !== undefined || is_dashboard) {
      const rows = hook_rows ?? sorted_rows(shown);
      return (target) => target.writePlainSheet(plain_groups(shown, rows, styles));
    }

    const spell = (formula: string): string => {
      const linked = links.fileFormula(formula);
      return hook?.modelFormula?.(linked, sheet.name) ?? linked;
    };
    return (target) =>
      target.writeSheet(
        sheet.id,
        (column, style) => styles.cellStyleId(sheet.columns[column]!, style),
        sheet.merges ?? [],
        cellsShownOtherwise(
          sheet,
          shown,
          content.cells?.pivotAreas(sheet.id) ?? [],
          styles,
          content.pivotOutputs !== undefined,
        ),
        spell,
      );
  };

  const written: SheetCells[] = [];
  for (const [index, sheet] of ordered.entries()) {
    checkAbort(context);
    // Excel has no dashboard sheet: it gets a worksheet of the dashboard's current values.
    const dashboard =
      sheet.kind === "dashboard"
        ? staticDashboard(
            sheet,
            dashboards.find((entry) => entry.sheet === sheet.id),
            context,
          )
        : undefined;
    const shown = dashboard?.sheet ?? (pivots ? pivots.withSavedOutput(sheet) : sheet);
    const description = describeSheet(snapshot, shown, {
      styles,
      context,
      sheetNumber: index + 1,
      tableStartId: next_table_id,
      hook,
      pivotRelationships: pivots?.sheetRelationships(shown.id),
      writeCharts:
        write_charts &&
        ((kept_parts) =>
          write_charts(snapshot, shown, index + 1, kept_parts, context, {
            pivotCharts:
              dashboard?.charts ??
              worksheet_pivot_charts(snapshot, sheet, content, pivots?.nativeIds),
            cellCharts: content.chartViews?.get(sheet.id),
          })),
      filteredRows: content.filteredRows?.get(sheet.id),
      slicers: slicers?.sheet(sheet.id),
      pictures: pictures.sheet(shown),
    });
    add_sheet_parts(sheet, index, description);
    file.addSheet(description.parts);
    written.push({ description, write: cells_of(sheet, shown, dashboard !== undefined) });
    yield;
  }

  const metadata = metadata_texts(
    snapshot,
    pivots?.nativeIds ?? new Set(),
    pivots?.keptOutputs ?? new Map(),
  );
  file.addSheet({
    name: metadata_sheet_name(snapshot),
    visibility: "veryHidden",
    rows: [],
    properties: "",
    beforeCells: `<dimension ref="A1:A${metadata.length}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/>`,
    afterCells: "",
    extensions: "",
    relationships: [],
  });

  for (const sheet of written) yield* sheet.write(file);
  yield* file.writePlainSheet(metadata.map((value, row) => [{ row, col: 0, format: 0, value }]));
  warn_of_lost_content(file, ordered, context);

  parts.add(pivots?.parts ?? [], pivots?.overrides);
  parts.add(slicers?.parts ?? [], slicers?.overrides);
  // Every sheet is described, so the pictures' images are all known.
  parts.add(pictures.parts, pictures.overrides);
  const relationships = new RelationshipNames("xl/workbook.xml");
  const extra_ids = (hook?.workbookRelationships ?? []).map((extra) => relationships.add(extra));
  const pivot_ids = (pivots?.workbookRelationships ?? []).map((extra) => relationships.add(extra));
  // A defined name can name a book that no cell names, so the names come before the links.
  const names = defined_names(snapshot, ordered, context, [
    ...(slicers?.definedNames ?? []),
    ...query_table_names,
    ...(hook?.definedNames ?? []),
  ]);
  const workbook_extra = hook?.workbookXml?.(extra_ids);
  const external_references = [...(workbook_extra?.externalReferences ?? [])];
  for (const [index, link] of links.written.entries()) {
    const target = `externalLinks/sheetwriteLink${index + 1}.xml`;
    const name = `xl/${target}`;
    const xml = externalLinkPartXml(link);
    parts.addOne(name, EXTERNAL_LINK_CONTENT, TEXT_ENCODER.encode(xml.part));
    parts.add([{ name: relationshipsPart(name), data: TEXT_ENCODER.encode(xml.relationships) }]);
    const id = relationships.add({ type: EXTERNAL_LINK_REL, target });
    external_references.push(`<externalReference r:id="${id}"/>`);
  }
  const slicer_ids = (slicers?.workbookRelationships ?? []).map((extra) =>
    relationships.add(extra),
  );
  const pivot_caches = [
    ...(workbook_extra?.pivotCaches ?? []),
    ...(pivots?.pivotCaches(pivot_ids) ?? []),
  ];
  // A workbook's theme colors live in its theme part. A kept part already holds them; a
  // workbook without one gets a part, so Excel colors its charts with them too.
  const theme_colors = snapshot.workbook.themeColors;
  const kept_theme = hook?.workbookRelationships?.some(({ type }) =>
    relationshipTypeMatches(type, "theme"),
  );
  if (theme_colors && !kept_theme) {
    parts.addOne(THEME_PART, THEME_CONTENT, TEXT_ENCODER.encode(themeXml(theme_colors)));
    relationships.add({ type: THEME_REL, target: THEME_PART.slice("xl/".length) });
  }
  parts.add(hook?.parts?.() ?? [], hook?.contentTypeOverrides);
  yield* parts.write(file);

  const of_package = new RelationshipNames("");
  for (const relationship of hook?.rootRelationships ?? []) of_package.add(relationship);
  const extensions = [
    ...slicerListExtensions("workbook", [
      workbook_extra?.slicerLists,
      slicers?.workbookLists(slicer_ids),
    ]),
    ...(hook?.workbookExtensions ?? []),
  ];
  file.finish({
    formats: TEXT_DECODER.decode(styles.toXml()),
    views: workbook_views(snapshot, ordered, context),
    externalReferences: external_references.join(""),
    names,
    calculation: ` fullCalcOnLoad="1"${iteration_attributes(snapshot)} forceFullCalc="1"`,
    // CT_Workbook places `<pivotCaches>` directly after `<calcPr>`, and ends with `<extLst>`.
    afterCalculation: [
      pivot_caches.length > 0 ? `<pivotCaches>${pivot_caches.join("")}</pivotCaches>` : "",
      extensions.length > 0 ? `<extLst>${extensions.join("")}</extLst>` : "",
    ].join(""),
    relationships: relationships.listed,
    packageRelationships: of_package.listed,
  });
}

function sorted_rows(sheet: SheetSnapshot): { row: number; cells: readonly AbsoluteCell[] }[] {
  return [...sheetRows(sheet)]
    .sort(([left], [right]) => left - right)
    .map(([row, cells]) => ({ row, cells: cells.sort((left, right) => left.col - right.col) }));
}

/** The cells of a sheet that no store has, in groups of about `PLAIN_GROUP_CELLS`. */
function* plain_groups(
  sheet: SheetSnapshot,
  rows: Iterable<{ readonly cells: readonly AbsoluteCell[] }>,
  styles: StylesRegistry,
): Generator<XlsxCellToWrite[]> {
  let group: XlsxCellToWrite[] = [];
  for (const { cells } of rows) {
    group.push(...plainCells(sheet, cells, styles));
    if (group.length < PLAIN_GROUP_CELLS) continue;
    yield group;
    group = [];
  }
  yield group;
}

/**
 * The bytes of the file, made while they are read. `snapshot` comes from `checkedSnapshot`, and
 * `cells` are its cells; they aren't needed when a hook gives the rows.
 */
export async function* streamWorkbook(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  resolve_hook: WorkbookWriteHookResolver | undefined,
  content: XlsxWorkbookExportContext,
  cells: XlsxStoreCells | undefined,
): AsyncGenerator<Uint8Array> {
  const [formulas, write_charts] = await Promise.all([
    exportWorkbookFormulas(snapshot),
    load_chart_writer(snapshot, content),
  ]);
  const file_context: XlsxCodecContext = { ...context, ...formulas };
  const hook = resolve_hook?.(snapshot, content);
  // Kept macros are the only reason to give the workbook another content type.
  const has_macros =
    hook?.contentTypeOverrides?.some(({ part }) => part === "xl/workbook.xml") === true;

  const file_limits = {
    partBytes: context.limits.maxEntryUncompressedBytes,
    fileBytes: context.limits.maxTotalUncompressedBytes,
  };
  const file = await (cells === undefined
    ? XlsxFile.open(has_macros, file_limits)
    : cells.openFile(has_macros, file_limits));
  let size = 0;
  function* taken(): Generator<Uint8Array> {
    const bytes = file.take();
    size += bytes.length;
    assertResource(context, "maxOutputBytes", size);
    for (let start = 0; start < bytes.length; start += CHUNK_BYTES) {
      yield bytes.subarray(start, start + CHUNK_BYTES);
    }
  }
  try {
    const turns = new PageTurns();
    for (const _ of write_workbook(file, snapshot, file_context, write_charts, hook, {
      ...content,
      cells,
    })) {
      checkAbort(context);
      assertResource(context, "maxCells", file.cellCount);
      if (!turns.isOver) continue;
      yield* taken();
      await turns.pause();
    }
    yield* taken();
  } catch (error) {
    const excess = xlsxFileExcess(error);
    if (excess === undefined) throw error;
    const is_part = excess.limit === context.limits.maxEntryUncompressedBytes;
    const resource = is_part ? "maxEntryUncompressedBytes" : "maxTotalUncompressedBytes";
    throw new XlsxResourceError(resource, excess.limit, excess.actual, context.operation);
  } finally {
    file.dispose();
  }
}

/** All bytes of a file as one. */
export async function joined(bytes: AsyncIterable<Uint8Array>): Promise<Uint8Array> {
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of bytes) {
    chunks.push(chunk);
    size += chunk.length;
  }

  return concat(chunks, size);
}
