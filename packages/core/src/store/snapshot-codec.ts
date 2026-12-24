import { dashboardFields } from "../dashboard.js";
import {
  measurePlainWorkbookSnapshot,
  recheckSnapshotResources,
  SnapshotValidationError,
  validateWorkbookSnapshot,
  WORKBOOK_SCHEMA_VERSION,
} from "../document-protocol.js";
import { cloneJsonValue } from "../plain-data.js";
import { CheckedSnapshot, claimOpenedSnapshot } from "../snapshot-check.js";
import type { SnapshotValidationOptions } from "../snapshot-limits.js";
import type { CellValue } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type {
  Sheet,
  SheetSnapshot,
  SnapshotCell,
  Workbook,
  WorkbookSnapshot,
  XlsxSourceSnapshot,
} from "../types/document.js";
import type { WorkbookMedia } from "../types/picture.js";
import type { Style } from "../types/style.js";
import type { StoreWindowReader } from "./window-reader.js";

/**
 * Reports a snapshot that would not load again, so that an edit which breaks
 * the document shows up before someone's file does. The limits a store was
 * opened with may be higher than the default ones, so those don't count.
 */
export function reportUnloadableSnapshot(snapshot: WorkbookSnapshot): void {
  const checked = validateWorkbookSnapshot(snapshot);
  const issues = checked.ok ? (checked.repairs ?? []) : checked.errors;
  const broken = issues.filter(({ code }) => code !== "resource-limit");
  if (broken.length === 0) return;

  console.error(
    "Sheetwrite: an edit broke the workbook, so it can't be opened again as it was saved. Please report this.",
    new SnapshotValidationError(broken),
  );
}

/**
 * Validate once at the trust boundary. A `CheckedSnapshot`, or the snapshot of
 * one that File > Open admitted for this load, was validated already; only its
 * checks that depend on `options` run again.
 */
export function checkSavedSnapshot(
  input: unknown,
  options: SnapshotValidationOptions,
): CheckedSnapshot {
  const proof = input instanceof CheckedSnapshot ? input : claimOpenedSnapshot(input);
  const { result: checked, serializedBytes: serialized_bytes } = proof
    ? { result: recheckSnapshotResources(proof, options), ...proof }
    : measurePlainWorkbookSnapshot(input, options);
  if (!checked.ok) {
    proof?.cells?.cells.dispose();
    throw new SnapshotValidationError(checked.errors);
  }
  for (const { path, message } of checked.repairs ?? []) {
    console.warn(`Sheetwrite repaired the opened workbook at ${path}: ${message}.`);
  }
  return new CheckedSnapshot(checked.value, serialized_bytes, proof?.cells);
}

/** The live workbook of a checked snapshot, with collections of its own. */
export function workbookOf(snapshot: WorkbookSnapshot): Workbook {
  return {
    activeSheet: snapshot.workbook.activeSheet,
    namedRanges: cloneJsonValue(snapshot.workbook.namedRanges),
    xlsxSource: snapshot.workbook.xlsxSource,
    // The engine copies non-default settings and drops defaults, so re-encoding never grows the snapshot.
    calculation: snapshot.workbook.calculation,
    defaultFont: snapshot.workbook.defaultFont && { ...snapshot.workbook.defaultFont },
    plainStyle: snapshot.workbook.plainStyle,
    themeColors: snapshot.workbook.themeColors && { ...snapshot.workbook.themeColors },
    // An empty model and no model are the same document, so only a non-empty one is kept.
    dataModel:
      snapshot.workbook.dataModel?.relationships.length ||
      snapshot.workbook.dataModel?.measures?.length ||
      snapshot.workbook.dataModel?.calculatedColumns?.length ||
      snapshot.workbook.dataModel?.dateTables?.length ||
      snapshot.workbook.dataModel?.hierarchies?.length ||
      snapshot.workbook.dataModel?.storedTables?.length
        ? cloneJsonValue(snapshot.workbook.dataModel)
        : undefined,
    // No queries and an empty list are the same document, so only a non-empty list is kept.
    queries: snapshot.workbook.queries?.length
      ? cloneJsonValue(snapshot.workbook.queries)
      : undefined,
    // No links and an empty list are the same document, so only a non-empty list is kept.
    externalLinks: snapshot.workbook.externalLinks?.length
      ? cloneJsonValue(snapshot.workbook.externalLinks)
      : undefined,
    media: snapshot.workbook.media?.length
      ? snapshot.workbook.media.map((entry) => ({ ...entry }))
      : undefined,
    sheets: snapshot.sheets.map((source) => {
      const row_heights = new Map<number, number>();
      const hidden_rows = new Set<number>();
      for (const [row, meta] of source.rowMeta ?? []) {
        if (meta.height !== undefined) row_heights.set(row, meta.height);
        if (meta.hidden) hidden_rows.add(row);
      }

      return {
        id: source.id,
        name: source.name,
        ...dashboardFields(source),
        visibility: source.visibility,
        tabColor: source.tabColor,
        rowCount: source.rowCount,
        columns: cloneJsonValue(source.columns) ?? [],
        frozenRows: source.frozenRows,
        frozenCols: source.frozenCols,
        activeCell: source.activeCell && { ...source.activeCell },
        zoom: source.zoom,
        rightToLeft: source.rightToLeft,
        split: cloneJsonValue(source.split),
        rowHeights: row_heights.size > 0 ? row_heights : undefined,
        hiddenRows: hidden_rows.size > 0 ? hidden_rows : undefined,
        merges: cloneJsonValue(source.merges),
        conditionalFormats: cloneJsonValue(source.conditionalFormats),
        hyperlinks: cloneJsonValue(source.hyperlinks),
        validationRules: cloneJsonValue(source.validationRules),
        protectedRanges: cloneJsonValue(source.protectedRanges),
        spillHolders: cloneJsonValue(source.spillHolders),
        notes: cloneJsonValue(source.notes),
        sortKeys: cloneJsonValue(source.sortKeys),
        sortState: cloneJsonValue(source.sortState),
        filters: cloneJsonValue(source.filters),
        autoFilter: cloneJsonValue(source.autoFilter),
        rowGroups: cloneJsonValue(source.rowGroups),
        tables: cloneJsonValue(source.tables),
        charts: cloneJsonValue(source.charts),
        pivots: cloneJsonValue(source.pivots),
        slicers: cloneJsonValue(source.slicers),
        pictures: cloneJsonValue(source.pictures),
      };
    }),
  };
}

/**
 * Encodes the live workbook as a snapshot. It holds the store's workbook,
 * window reader and handle-to-sheet list by reference and copies nothing
 * until `encode` runs.
 */
export class StoreSnapshotCodec {
  private has_cells: ((sheet: Sheet) => boolean) | undefined;

  constructor(
    private readonly workbook: Workbook,
    private readonly windowReader: StoreWindowReader,
  ) {}

  private persisted_cells(sheet: SheetId): SnapshotCell[] {
    const persisted = this.windowReader.capturePersistedCells(sheet);
    const cells: SnapshotCell[] = [];
    // Cells with the same format share one copy of it, which is apart from the store's.
    const copies = new Map<Style, Style>();
    // Formula offsets ascend with the cells, so one cursor finds each cell's source.
    let next_formula = 0;
    for (let index = 0; index < persisted.values.length; index++) {
      const row = persisted.coordinates[index * 2]!;
      const col = persisted.coordinates[index * 2 + 1]!;
      let formula: string | undefined;
      if (persisted.formulaOffsets[next_formula] === index) {
        formula = persisted.formulaSources[next_formula];
        next_formula += 1;
      }
      const own_style = persisted.styles[index];
      let style: Style | undefined;
      if (own_style) {
        style = copies.get(own_style);
        if (style === undefined) {
          style = cloneJsonValue(own_style);
          copies.set(own_style, style);
        }
      }
      const error = persisted.errors.get(index);
      const value: CellValue = formula
        ? { kind: "formula", src: formula }
        : error !== undefined
          ? { kind: "error", error }
          : { kind: "literal", value: persisted.values[index] ?? null };
      cells.push(
        style
          ? { rowOffset: row, colOffset: col, value, style }
          : { rowOffset: row, colOffset: col, value },
      );
    }
    return cells;
  }

  /** `take`, whose snapshots have no cells for the sheets that `hasCells` is false for. */
  withoutCells<T>(hasCells: (sheet: Sheet) => boolean, take: () => T): T {
    this.has_cells = hasCells;
    try {
      return take();
    } finally {
      this.has_cells = undefined;
    }
  }

  encode(documentId: string | undefined, documentVersion: number | undefined): WorkbookSnapshot {
    const sheets: SheetSnapshot[] = this.workbook.sheets.map((sheet, order) => {
      const row_meta_rows = new Set<number>([
        ...(sheet.rowHeights?.keys() ?? []),
        ...(sheet.hiddenRows?.values() ?? []),
      ]);
      const row_meta = [...row_meta_rows]
        .sort((left, right) => left - right)
        .map(
          (row) =>
            [
              row,
              {
                ...(sheet.rowHeights?.has(row) ? { height: sheet.rowHeights.get(row) } : {}),
                ...(sheet.hiddenRows?.has(row) ? { hidden: true } : {}),
              },
            ] as const,
        );

      const has_cells = this.has_cells?.(sheet) ?? true;
      const cells = has_cells ? this.persisted_cells(sheet.id) : [];

      return {
        id: sheet.id,
        name: sheet.name,
        order,
        ...dashboardFields(sheet),
        ...(sheet.visibility !== undefined ? { visibility: sheet.visibility } : {}),
        ...(sheet.tabColor !== undefined ? { tabColor: sheet.tabColor } : {}),
        rowCount: sheet.rowCount,
        columns: cloneJsonValue(sheet.columns) ?? [],
        ...(sheet.frozenRows !== undefined ? { frozenRows: sheet.frozenRows } : {}),
        ...(sheet.frozenCols !== undefined ? { frozenCols: sheet.frozenCols } : {}),
        ...(sheet.activeCell !== undefined ? { activeCell: { ...sheet.activeCell } } : {}),
        ...(sheet.zoom !== undefined ? { zoom: sheet.zoom } : {}),
        ...(sheet.rightToLeft !== undefined ? { rightToLeft: sheet.rightToLeft } : {}),
        ...(sheet.split !== undefined ? { split: cloneJsonValue(sheet.split) } : {}),
        ...(row_meta.length > 0 ? { rowMeta: row_meta.map(([row, meta]) => [row, meta]) } : {}),
        ...(sheet.merges?.length ? { merges: cloneJsonValue(sheet.merges) } : {}),
        ...(sheet.conditionalFormats?.length
          ? { conditionalFormats: cloneJsonValue(sheet.conditionalFormats) }
          : {}),
        ...(sheet.hyperlinks?.length ? { hyperlinks: cloneJsonValue(sheet.hyperlinks) } : {}),
        ...(sheet.validationRules?.length
          ? { validationRules: cloneJsonValue(sheet.validationRules) }
          : {}),
        ...(sheet.protectedRanges?.length
          ? { protectedRanges: cloneJsonValue(sheet.protectedRanges) }
          : {}),
        ...(sheet.spillHolders?.length ? { spillHolders: cloneJsonValue(sheet.spillHolders) } : {}),
        ...(sheet.notes?.length ? { notes: cloneJsonValue(sheet.notes) } : {}),
        ...(sheet.sortKeys?.length ? { sortKeys: cloneJsonValue(sheet.sortKeys) } : {}),
        ...(sheet.sortState ? { sortState: cloneJsonValue(sheet.sortState) } : {}),
        ...(sheet.filters?.length ? { filters: cloneJsonValue(sheet.filters) } : {}),
        ...(sheet.autoFilter ? { autoFilter: cloneJsonValue(sheet.autoFilter) } : {}),
        ...(sheet.rowGroups?.length ? { rowGroups: cloneJsonValue(sheet.rowGroups) } : {}),
        ...(sheet.tables?.length ? { tables: cloneJsonValue(sheet.tables) } : {}),
        ...(sheet.charts?.length ? { charts: cloneJsonValue(sheet.charts) } : {}),
        ...(sheet.pivots?.length ? { pivots: cloneJsonValue(sheet.pivots) } : {}),
        ...(sheet.slicers?.length ? { slicers: cloneJsonValue(sheet.slicers) } : {}),
        ...(sheet.pictures?.length ? { pictures: cloneJsonValue(sheet.pictures) } : {}),
        cells:
          cells.length > 0
            ? [
                {
                  startRow: 0,
                  startCol: 0,
                  rowCount: sheet.rowCount,
                  colCount: sheet.columns.length,
                  cells,
                },
              ]
            : [],
      };
    });

    return {
      schemaVersion: WORKBOOK_SCHEMA_VERSION,
      ...(documentId !== undefined ? { documentId } : {}),
      ...(documentVersion !== undefined ? { version: documentVersion } : {}),
      workbook: {
        activeSheet: this.workbook.activeSheet,
        ...(this.workbook.namedRanges?.length
          ? { namedRanges: cloneJsonValue(this.workbook.namedRanges) }
          : {}),
        // Frozen by the store, so every snapshot shares it instead of copying the payloads.
        ...(this.workbook.xlsxSource ? { xlsxSource: this.workbook.xlsxSource } : {}),
        ...(this.workbook.calculation ? { calculation: { ...this.workbook.calculation } } : {}),
        ...(this.workbook.defaultFont ? { defaultFont: { ...this.workbook.defaultFont } } : {}),
        // Always there: a workbook without it is one that 0.8 saved.
        ...(this.workbook.plainStyle ? { plainStyle: this.workbook.plainStyle } : {}),
        ...(this.workbook.themeColors ? { themeColors: { ...this.workbook.themeColors } } : {}),
        ...(this.workbook.dataModel ? { dataModel: cloneJsonValue(this.workbook.dataModel) } : {}),
        ...(this.workbook.queries ? { queries: cloneJsonValue(this.workbook.queries) } : {}),
        ...(this.workbook.externalLinks?.length
          ? { externalLinks: cloneJsonValue(this.workbook.externalLinks) }
          : {}),
        ...shown_media(this.workbook.media, this.workbook.sheets),
      },
      sheets,
    };
  }
}

/**
 * The images some picture shows. Media is never removed while the document
 * is open, so undoing a picture's removal finds its image; a saved copy
 * leaves out the images no picture shows any more.
 */
function shown_media(
  media: readonly WorkbookMedia[] | undefined,
  sheets: readonly Sheet[],
): { media?: WorkbookMedia[] } {
  if (!media?.length) return {};
  const shown = new Set<string>();
  for (const sheet of sheets) {
    for (const picture of sheet.pictures ?? []) shown.add(picture.media);
  }
  const kept = media.filter((entry) => shown.has(entry.id)).map((entry) => ({ ...entry }));
  return kept.length > 0 ? { media: kept } : {};
}

/**
 * Freeze retained OOXML graphs so snapshots can share them by reference.
 * Payload strings are shared, not copied; already frozen parts keep their
 * identity so the XLSX backend's per-part CRC verification stays cached.
 */
export function freezeXlsxSource(source: XlsxSourceSnapshot): XlsxSourceSnapshot {
  return Object.freeze({
    parts: Object.freeze(
      source.parts.map((part) => (Object.isFrozen(part) ? part : Object.freeze({ ...part }))),
    ),
    graphs: Object.freeze(
      source.graphs.map((graph) =>
        Object.freeze({
          ...graph,
          parts: Object.freeze([...graph.parts]),
          dependencies: Object.freeze(
            graph.dependencies.map((dependency) => Object.freeze({ ...dependency })),
          ),
        }),
      ),
    ),
    ...(source.dropped ? { dropped: Object.freeze([...source.dropped]) } : {}),
  });
}
