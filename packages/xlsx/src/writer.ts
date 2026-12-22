import type {
  CellScalar,
  CellStyle,
  ChartView,
  DashboardExport,
  SheetId,
  PivotDefinition,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
  WorkbookTable,
} from "@sheetwrite/core";
import {
  colToA1,
  DEFAULT_MAX_CHANGE,
  DEFAULT_MAX_ITERATIONS,
  type ScalarSort,
  sheetNameKey,
  validateSheetName,
} from "@sheetwrite/core/codec";

import type { PivotChartData, writeCharts } from "./chart-write.js";
import { staticDashboard, warnStaticDashboards } from "./dashboard.js";
import type { DrawingObject } from "./drawing-write.js";
import { SHEET_METADATA_CONTENT, SHEET_METADATA_REL, sheetMetadataXml } from "./dynamic-array.js";
import {
  EXTERNAL_LINK_CONTENT,
  EXTERNAL_LINK_REL,
  ExternalLinkExport,
  externalLinkPartXml,
} from "./external-links.js";
import { MAIN_NS, META_MARKER, META_STEM, RELATIONSHIPS_NS, sheetPrintName } from "./format.js";
import { exportWorkbookFormulas, formulaSpelling } from "./formula.js";
import type { ModelPivotParts } from "./model/model-pivot.js";
import {
  type ContentTypeOverride,
  contentTypesXml,
  relationshipsXml,
  relationshipTypeMatches,
} from "./opc.js";
import { PictureParts } from "./picture-write.js";
import { prepareSlicers, slicerFields } from "./pivot-slicers.js";
import { borrowPivotSort } from "./pivot-sort.js";
import { preparePivots } from "./pivot.js";
import type { QueryConnection } from "./query-connection.js";
import { QUERY_TABLE_CONTENT, type QueryTableBinding } from "./query-table.js";
import {
  assertResource,
  boundedErrorText,
  checkAbort,
  emitWarning,
  validateExportSnapshot,
  type XlsxCodecContext,
} from "./resources.js";
import { type SlicerLists, slicerListExtensions } from "./slicers.js";
import { StylesRegistry } from "./styles.js";
import { THEME_CONTENT, THEME_PART, THEME_REL, themeXml } from "./theme-xml.js";
import { type FormulaValue, quotedSheet, type SpillOutput } from "./writer-cells.js";
import { writeSheet, type SheetWriteResult } from "./writer-sheet.js";
import { SHARED_STRINGS_CONTENT, SHARED_STRINGS_REL, SharedStringTable } from "./writer-strings.js";
import { encodeXstring, escapeXml, XmlBuffer } from "./xml.js";
import { writeZip, zipChunks, type ZipPart } from "./zip.js";

const TEXT_ENCODER = new TextEncoder();
const OFFICE_DOCUMENT_REL = `${RELATIONSHIPS_NS}/officeDocument`;
const WORKSHEET_REL = `${RELATIONSHIPS_NS}/worksheet`;
const STYLES_REL = `${RELATIONSHIPS_NS}/styles`;
const WORKBOOK_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const WORKSHEET_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const STYLES_CONTENT = "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const COMMENTS_CONTENT = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const VML_CONTENT = "application/vnd.openxmlformats-officedocument.vmlDrawing";
const TABLE_CONTENT = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const META_CHUNK = 30_000;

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
  content: EngineContent,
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

function metadata_sheet_xml(
  snapshot: WorkbookSnapshot,
  native_pivots: ReadonlySet<string>,
  kept_outputs: KeptOutputs,
  context: XlsxCodecContext,
): Uint8Array {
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
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  xml.append(
    `<worksheet xmlns="${MAIN_NS}"><dimension ref="A1:A${chunks.length}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData>`,
  );
  for (const [index, chunk] of chunks.entries()) {
    xml.append(
      `<row r="${index + 1}"><c r="A${index + 1}" t="inlineStr"><is><t xml:space="preserve">`,
    );
    xml.appendText(chunk);
    xml.append("</t></is></c></row>");
  }
  xml.append("</sheetData></worksheet>");
  return xml.finish();
}

function workbook_xml(
  snapshot: WorkbookSnapshot,
  ordered: readonly SheetSnapshot[],
  metadata_name: string,
  context: XlsxCodecContext,
  pivot_caches: readonly string[],
  external_references: readonly string[],
  extensions: readonly string[],
  /**
   * Whole `<definedName>` elements the codec writes itself: those of the
   * slicer and timeline caches, the hidden name of each query table's range,
   * and the hidden `_xlcn.` name of each data model table.
   */
  codec_names: readonly string[],
): Uint8Array {
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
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
  xml.append(
    `<workbook xmlns="${MAIN_NS}" xmlns:r="${RELATIONSHIPS_NS}"><bookViews><workbookView activeTab="${active_tab}"/></bookViews><sheets>`,
  );
  for (const [index, sheet] of ordered.entries()) {
    const state =
      sheet.visibility === "hidden" || sheet.visibility === "veryHidden"
        ? ` state="${sheet.visibility}"`
        : "";
    xml.append(
      `<sheet name="${escapeXml(encodeXstring(sheet.name))}" sheetId="${index + 1}"${state} r:id="rId${index + 1}"/>`,
    );
  }
  xml.append(
    `<sheet name="${escapeXml(encodeXstring(metadata_name))}" sheetId="${ordered.length + 1}" state="veryHidden" r:id="rId${ordered.length + 1}"/></sheets>`,
  );
  // CT_Workbook places `<externalReferences>` after `<sheets>`, before `<definedNames>`.
  if (external_references.length > 0) {
    xml.append(`<externalReferences>${external_references.join("")}</externalReferences>`);
  }
  if (
    snapshot.workbook.namedRanges?.length ||
    ordered.some((sheet) => sheet.autoFilter) ||
    codec_names.length > 0
  ) {
    xml.append("<definedNames>");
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
    xml.append("</definedNames>");
  }
  xml.append(`<calcPr fullCalcOnLoad="1"${iteration_attributes(snapshot)} forceFullCalc="1"/>`);
  // CT_Workbook places `<pivotCaches>` directly after `<calcPr>`.
  if (pivot_caches.length > 0) xml.append(`<pivotCaches>${pivot_caches.join("")}</pivotCaches>`);
  // CT_Workbook ends with `<extLst>`.
  if (extensions.length > 0) xml.append(`<extLst>${extensions.join("")}</extLst>`);
  xml.append("</workbook>");
  return xml.finish();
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

/** What only core's engine computes for an export: values that Excel shows as cells and charts. */
export interface EngineContent {
  /** Static content of each dashboard sheet. */
  readonly dashboards?: readonly DashboardExport[];
  /** Current output of each worksheet pivot, by sheet; item IDs are pivot IDs. */
  readonly pivotOutputs?: readonly DashboardExport[];
  /** The resolved view of each worksheet chart over a pivot, by sheet and chart ID. */
  readonly pivotCharts?: ReadonlyMap<SheetId, ReadonlyMap<string, ChartView>>;
  /** The resolved view of each worksheet chart over cells, by sheet and chart ID. */
  readonly chartViews?: ReadonlyMap<SheetId, ReadonlyMap<string, ChartView>>;
  /** The rows each worksheet AutoFilter hides, by sheet; Excel stores them hidden. */
  readonly filteredRows?: ReadonlyMap<SheetId, readonly number[]>;
  /** The installed spills of each worksheet, by sheet; Excel keeps their values in the covered cells. */
  readonly spills?: ReadonlyMap<SheetId, readonly SpillOutput[]>;
  /** The current value of each worksheet formula, by sheet; Excel caches them in `<v>`. */
  readonly formulaValues?: ReadonlyMap<SheetId, readonly FormulaValue[]>;
  /** The values of each calculated column of the data model, by ID, one per data row of its table. */
  readonly calculatedColumns?: ReadonlyMap<string, readonly CellScalar[]>;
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
  content: EngineContent,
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
  content: EngineContent | undefined,
): Promise<typeof writeCharts | undefined> {
  const has_charts =
    snapshot.sheets.some((sheet) => (sheet.charts?.length ?? 0) > 0) ||
    content?.dashboards?.some((dashboard) =>
      dashboard.items.some((item) => item.chart !== undefined),
    ) === true;
  return has_charts ? (await import("./chart-write.js")).writeCharts : undefined;
}

/** Yield worksheet data before constructing later parts, bounded by the XML/ZIP chunk windows. */
function* write_workbook_parts(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  write_charts: typeof writeCharts | undefined,
  sort_items: ScalarSort | undefined,
  resolve_hook?: WorkbookWriteHookResolver,
  content: EngineContent = {},
): Generator<ZipPart> {
  const dashboards = content.dashboards ?? [];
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
  snapshot = checked.value;
  const hook = resolve_hook?.(snapshot, content);
  const links = new ExternalLinkExport(
    snapshot.workbook.externalLinks ?? [],
    hook?.externalBooks ?? [],
  );
  context.externalFormula = (formula) => links.fileFormula(formula);
  if (hook?.modelFormula) context.modelFormula = hook.modelFormula;
  const shared_strings = new SharedStringTable(context.limits.maxSharedStrings);
  context.sharedStrings = shared_strings;
  const ordered = [...snapshot.sheets].sort((left, right) => left.order - right.order);
  if (ordered.some((sheet) => sheet.kind === "dashboard")) warnStaticDashboards(context);
  const styles = new StylesRegistry(context, snapshot.workbook.defaultFont);
  const pivots =
    sort_items &&
    preparePivots(snapshot, ordered, styles, context, sort_items, {
      outputs: content.pivotOutputs,
      itemizedFields: slicerFields(ordered),
      ...(hook?.modelPivot
        ? { modelPivot: (pivot: PivotDefinition) => hook.modelPivot?.(pivot) }
        : {}),
    });
  const slicers = prepareSlicers(snapshot, ordered, pivots, hook?.slicerCacheNames, context);
  const pictures = new PictureParts(snapshot, hook?.keptPartNames ?? new Set(), context);
  const metadata_name = metadata_sheet_name(snapshot);
  const overrides: ContentTypeOverride[] = [
    { part: "xl/workbook.xml", contentType: WORKBOOK_CONTENT },
    { part: "xl/styles.xml", contentType: STYLES_CONTENT },
  ];
  const workbook_relationships = [];
  let next_table_id = 1;
  let dynamic_arrays = false;
  const query_table_names: string[] = [];
  const query_table_name_keys = new Set(
    (snapshot.workbook.namedRanges ?? []).map(
      (named) => `${named.scope ?? ""}\n${named.name.toUpperCase()}`,
    ),
  );
  for (const [index, sheet] of ordered.entries()) {
    checkAbort(context);
    const number = index + 1;
    const part = `xl/worksheets/sheet${number}.xml`;
    let result: SheetWriteResult | undefined;
    const sheet_table_id = next_table_id;
    // Excel has no dashboard sheet: it gets a worksheet of the dashboard's current values.
    const dashboard =
      sheet.kind === "dashboard"
        ? staticDashboard(
            sheet,
            dashboards.find((entry) => entry.sheet === sheet.id),
            context,
          )
        : undefined;
    function* chunks(export_sheet: SheetSnapshot): Generator<Uint8Array> {
      result = yield* writeSheet(
        snapshot,
        export_sheet,
        styles,
        context,
        number,
        sheet_table_id,
        hook,
        pivots?.sheetRelationships(export_sheet.id),
        write_charts &&
          ((kept_parts) =>
            write_charts(snapshot, export_sheet, number, kept_parts, context, {
              pivotCharts:
                dashboard?.charts ??
                worksheet_pivot_charts(snapshot, sheet, content, pivots?.nativeIds),
              cellCharts: content.chartViews?.get(sheet.id),
            })),
        content.filteredRows?.get(sheet.id),
        content.spills?.get(sheet.id),
        content.formulaValues?.get(sheet.id),
        slicers?.sheet(sheet.id),
        pictures.sheet(export_sheet),
      );
    }
    const export_sheet = dashboard?.sheet ?? (pivots ? pivots.withSavedOutput(sheet) : sheet);
    yield { name: part, data: chunks(export_sheet) };
    if (!result) throw new Error(`Sheetwrite: worksheet ${part} was not consumed before advancing`);
    dynamic_arrays ||= result.dynamicArrays;
    overrides.push({ part, contentType: WORKSHEET_CONTENT });
    workbook_relationships.push({
      id: `rId${number}`,
      type: WORKSHEET_REL,
      target: `worksheets/sheet${number}.xml`,
    });
    if (result.relationships) {
      yield { name: `xl/worksheets/_rels/sheet${number}.xml.rels`, data: result.relationships };
    }
    if (result.comments && result.vml) {
      yield { name: `xl/comments${number}.xml`, data: result.comments };
      yield { name: `xl/drawings/vmlDrawing${number}.vml`, data: result.vml };
      overrides.push({ part: `xl/comments${number}.xml`, contentType: COMMENTS_CONTENT });
      overrides.push({ part: `xl/drawings/vmlDrawing${number}.vml`, contentType: VML_CONTENT });
    }
    for (const table of result.tables) {
      yield { name: table.part, data: table.xml };
      overrides.push({ part: table.part, contentType: TABLE_CONTENT });
      if (table.queryTable) {
        const rels = table.part.replace(/^xl\/tables\//u, "xl/tables/_rels/") + ".rels";
        yield { name: rels, data: table.queryTable.rels };
        yield { name: table.queryTable.part, data: table.queryTable.xml };
        overrides.push({ part: table.queryTable.part, contentType: QUERY_TABLE_CONTENT });
        // Excel names each query table's range after its queryTable, hidden and scoped to the
        // sheet, and repairs a file whose query table lacks the name.
        const key = `${sheet.id}\n${table.queryTable.name.toUpperCase()}`;
        if (!query_table_name_keys.has(key)) {
          query_table_name_keys.add(key);
          const { start, end } = table.queryTable.range;
          const source = `${quotedSheet(sheet.name)}!$${colToA1(start.col)}$${start.row + 1}:$${colToA1(end.col)}$${end.row + 1}`;
          query_table_names.push(
            `<definedName name="${escapeXml(table.queryTable.name)}" localSheetId="${index}" hidden="1">${escapeXml(encodeXstring(source))}</definedName>`,
          );
        }
      }
    }
    next_table_id += result.tables.length;
    for (const part of result.chartParts ?? []) yield part;
    overrides.push(...(result.chartOverrides ?? []));
  }
  for (const part of pivots?.parts ?? []) yield part;
  overrides.push(...(pivots?.overrides ?? []));
  for (const part of slicers?.parts ?? []) yield part;
  overrides.push(...(slicers?.overrides ?? []));
  // Every sheet is written, so the pictures' images are all known.
  for (const part of pictures.parts) yield part;
  overrides.push(...pictures.overrides);
  const metadata_number = ordered.length + 1;
  const metadata_part = `xl/worksheets/sheet${metadata_number}.xml`;
  yield {
    name: metadata_part,
    data: metadata_sheet_xml(
      snapshot,
      pivots?.nativeIds ?? new Set(),
      pivots?.keptOutputs ?? new Map(),
      context,
    ),
  };
  overrides.push({ part: metadata_part, contentType: WORKSHEET_CONTENT });
  workbook_relationships.push({
    id: `rId${metadata_number}`,
    type: WORKSHEET_REL,
    target: `worksheets/sheet${metadata_number}.xml`,
  });
  workbook_relationships.push({
    id: `rId${metadata_number + 1}`,
    type: STYLES_REL,
    target: "styles.xml",
  });
  const extra_ids = (hook?.workbookRelationships ?? []).map((relationship, index) => {
    const id = `rId${metadata_number + 2 + index}`;
    workbook_relationships.push({ ...relationship, id });
    return id;
  });
  const pivot_ids = (pivots?.workbookRelationships ?? []).map((relationship, index) => {
    const id = `rId${metadata_number + 2 + extra_ids.length + index}`;
    workbook_relationships.push({ ...relationship, id });
    return id;
  });
  // A defined name can name a book that no cell names, so its link is known before the parts.
  for (const named of snapshot.workbook.namedRanges ?? []) {
    if (named.range === undefined)
      links.fileFormula(formulaSpelling(context.formulas, named.formula));
  }
  const workbook_extra = hook?.workbookXml?.(extra_ids);
  const external_references = [...(workbook_extra?.externalReferences ?? [])];
  for (const [index, link] of links.written.entries()) {
    const id = `rId${metadata_number + 2 + extra_ids.length + pivot_ids.length + index}`;
    const name = `externalLinks/sheetwriteLink${index + 1}.xml`;
    const xml = externalLinkPartXml(link);
    yield { name: `xl/${name}`, data: TEXT_ENCODER.encode(xml.part) };
    yield {
      name: `xl/externalLinks/_rels/sheetwriteLink${index + 1}.xml.rels`,
      data: TEXT_ENCODER.encode(xml.relationships),
    };
    overrides.push({ part: `xl/${name}`, contentType: EXTERNAL_LINK_CONTENT });
    workbook_relationships.push({ id, type: EXTERNAL_LINK_REL, target: name });
    external_references.push(`<externalReference r:id="${id}"/>`);
  }
  const slicer_ids = (slicers?.workbookRelationships ?? []).map((relationship) => {
    const id = `rId${workbook_relationships.length + 1}`;
    workbook_relationships.push({ ...relationship, id });
    return id;
  });
  const pivot_caches = [
    ...(workbook_extra?.pivotCaches ?? []),
    ...(pivots?.pivotCaches(pivot_ids) ?? []),
  ];
  // The worksheets are written, so every rich error value is known.
  const rich_values = context.richErrorValues?.size ?? 0;
  if (dynamic_arrays || rich_values > 0) {
    yield {
      name: "xl/metadata.xml",
      data: TEXT_ENCODER.encode(sheetMetadataXml(dynamic_arrays, rich_values)),
    };
    overrides.push({ part: "xl/metadata.xml", contentType: SHEET_METADATA_CONTENT });
    workbook_relationships.push({
      id: `rId${workbook_relationships.length + 1}`,
      type: SHEET_METADATA_REL,
      target: "metadata.xml",
    });
  }
  for (const part of context.richErrorValues?.parts() ?? []) {
    yield { name: part.name, data: TEXT_ENCODER.encode(part.xml) };
    overrides.push({ part: part.name, contentType: part.contentType });
    workbook_relationships.push({
      id: `rId${workbook_relationships.length + 1}`,
      type: part.relationship,
      target: part.target,
    });
  }
  // The worksheets are written, so the table is complete.
  if (shared_strings.size > 0) {
    yield { name: "xl/sharedStrings.xml", data: shared_strings.xml(context) };
    overrides.push({ part: "xl/sharedStrings.xml", contentType: SHARED_STRINGS_CONTENT });
    workbook_relationships.push({
      id: `rId${workbook_relationships.length + 1}`,
      type: SHARED_STRINGS_REL,
      target: "sharedStrings.xml",
    });
  }
  // A workbook's theme colors live in its theme part. A kept part already holds them; a
  // workbook without one gets a part, so Excel colors its charts with them too.
  const theme_colors = snapshot.workbook.themeColors;
  const kept_theme = workbook_relationships.some((relationship) =>
    relationshipTypeMatches(relationship.type, "theme"),
  );
  if (theme_colors && !kept_theme) {
    yield { name: THEME_PART, data: TEXT_ENCODER.encode(themeXml(theme_colors)) };
    overrides.push({ part: THEME_PART, contentType: THEME_CONTENT });
    workbook_relationships.push({
      id: `rId${workbook_relationships.length + 1}`,
      type: THEME_REL,
      target: THEME_PART.slice("xl/".length),
    });
  }
  yield { name: "xl/styles.xml", data: styles.toXml() };
  yield {
    name: "xl/workbook.xml",
    data: workbook_xml(
      snapshot,
      ordered,
      metadata_name,
      context,
      pivot_caches,
      external_references,
      [
        ...slicerListExtensions("workbook", [
          workbook_extra?.slicerLists,
          slicers?.workbookLists(slicer_ids),
        ]),
        ...(hook?.workbookExtensions ?? []),
      ],
      [...(slicers?.definedNames ?? []), ...query_table_names, ...(hook?.definedNames ?? [])],
    ),
  };
  yield {
    name: "xl/_rels/workbook.xml.rels",
    data: relationshipsXml(workbook_relationships, context),
  };
  yield {
    name: "_rels/.rels",
    data: relationshipsXml(
      [
        { id: "rId1", type: OFFICE_DOCUMENT_REL, target: "xl/workbook.xml" },
        ...(hook?.rootRelationships ?? []).map((relationship, index) => ({
          ...relationship,
          id: `rId${index + 2}`,
        })),
      ],
      context,
    ),
  };
  const override_map = new Map(overrides.map((override) => [override.part, override]));
  for (const override of hook?.contentTypeOverrides ?? [])
    override_map.set(override.part, override);
  yield {
    name: "[Content_Types].xml",
    data: contentTypesXml([...override_map.values()], context, hook?.contentTypeDefaults),
  };
  yield* hook?.parts?.() ?? [];
}

export async function writeWorkbook(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  hook?: WorkbookWriteHookResolver,
  content?: EngineContent,
): Promise<Uint8Array> {
  const [
    { formulas, arrayFormulas: array_formulas, refusedFormulas: refused_formulas },
    write_charts,
  ] = await Promise.all([exportWorkbookFormulas(snapshot), load_chart_writer(snapshot, content)]);
  const pivot_sort = await borrowPivotSort(snapshot);
  try {
    return await writeZip(
      write_workbook_parts(
        snapshot,
        { ...context, formulas, arrayFormulas: array_formulas, refusedFormulas: refused_formulas },
        write_charts,
        pivot_sort?.sort,
        hook,
        content,
      ),
      context,
    );
  } finally {
    pivot_sort?.release();
  }
}

export async function* streamWorkbook(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  hook?: WorkbookWriteHookResolver,
  content?: EngineContent,
): AsyncGenerator<Uint8Array> {
  const [{ formulas, arrayFormulas: array_formulas }, write_charts] = await Promise.all([
    exportWorkbookFormulas(snapshot),
    load_chart_writer(snapshot, content),
  ]);
  const pivot_sort = await borrowPivotSort(snapshot);
  try {
    yield* zipChunks(
      write_workbook_parts(
        snapshot,
        { ...context, formulas, arrayFormulas: array_formulas },
        write_charts,
        pivot_sort?.sort,
        hook,
        content,
      ),
      context,
    );
  } finally {
    pivot_sort?.release();
  }
}
