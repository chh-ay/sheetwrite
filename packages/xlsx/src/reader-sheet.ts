import type { SheetSnapshot, SheetSplit } from "@sheetwrite/core";
import {
  MAX_HYPERLINK_DISPLAY_LENGTH,
  MAX_VALIDATION_RULES,
  type XlsxCells,
  type XlsxRowRun,
} from "@sheetwrite/core/codec";

import { type CellRect, parseCellReference } from "./cell-reference.js";
import {
  FULL_ZOOM_PERCENT,
  MAIN_NAMESPACES,
  MAX_ZOOM_PERCENT,
  META_STEM,
  metadataSheetHead,
  MIN_ZOOM_PERCENT,
  TWIPS_PER_PIXEL,
} from "./format.js";
import { OpcPackage, relationshipTypeMatches } from "./opc.js";
import { isRetainedRelationship } from "./preservation.js";
import { parseAutoFilter, rowMetaShownByFilter } from "./reader-autofilter.js";
import { valueCells, warnOldArrays } from "./reader-cells.js";
import { parseColumns } from "./reader-columns.js";
import { parseComments } from "./reader-comments.js";
import { parseHyperlinks } from "./reader-hyperlinks.js";
import { hasConditionalFormats, parseConditionalFormats, parseValidation } from "./reader-rules.js";
import { parseTables, parseSortState } from "./reader-tables.js";
import type { ParsedSheet, WorkbookSheetReference, ReaderResourceUsage } from "./reader-types.js";
import { readerFailure, parseRange } from "./reader-values.js";
import { assertResource, emitWarning, type XlsxCodecContext } from "./resources.js";
import { roomFor, type SheetRoom, roomWithin } from "./sheet-room.js";
import { ParsedStyles } from "./styles.js";
import { assertXmlRoot, parseXml, xmlAttribute, xmlBoolean, xmlChild, xmlChildren } from "./xml.js";

type RowGroups = NonNullable<SheetSnapshot["rowGroups"]>;

/**
 * The row outline groups: for each level, each run of consecutive outlined
 * rows at that level or deeper. A group is collapsed when its last row or the
 * row after it is marked collapsed, or when every row of the group is hidden.
 * Each level is one walk over the outlined rows in order.
 */
function outline_row_groups(
  levels: ReadonlyMap<number, number>,
  collapsed_rows: ReadonlySet<number>,
  hidden_rows: ReadonlySet<number>,
): RowGroups {
  const rows = Uint32Array.from(levels.keys()).sort();
  const row_levels = Uint8Array.from(rows, (row) => levels.get(row) ?? 0);
  const max_level = row_levels.reduce((maximum, level) => Math.max(maximum, level), 0);
  const groups: RowGroups = [];

  for (let level = 1; level <= max_level; level++) {
    let start = -1;
    let end = -1;
    let all_hidden = true;
    const close = (): void => {
      const collapsed = collapsed_rows.has(end + 1) || collapsed_rows.has(end) || all_hidden;
      groups.push({ start, end, collapsed });
    };

    rows.forEach((row, index) => {
      if ((row_levels[index] ?? 0) < level) return;

      if (start >= 0 && row === end + 1) {
        end = row;
        all_hidden &&= hidden_rows.has(row);
        return;
      }

      if (start >= 0) close();
      start = row;
      end = row;
      all_hidden = hidden_rows.has(row);
    });

    if (start >= 0) close();
  }

  return groups;
}

type RowMeta = NonNullable<SheetSnapshot["rowMeta"]>;

interface SheetRows {
  readonly rowMeta: RowMeta;
  readonly outlineLevels: ReadonlyMap<number, number>;
  readonly collapsedRows: ReadonlySet<number>;
  /** The last row with a setting that is kept, or -1. */
  readonly maxRow: number;
}

function sheet_rows(runs: readonly XlsxRowRun[], context: XlsxCodecContext): SheetRows {
  const row_meta: RowMeta = [];
  const outline_levels = new Map<number, number>();
  const collapsed_rows = new Set<number>();
  let max_row = -1;
  for (const run of runs) {
    assertResource(context, "maxRowsPerSheet", run.last + 1);
    const has_height = run.hasOwnHeight && run.height !== undefined && run.height > 0;
    // LibreOffice names the sheet's last row for its usual height alone.
    if (!has_height && !run.isHidden && run.outlineLevel === 0 && !run.isCollapsed) continue;

    max_row = Math.max(max_row, run.last);
    for (let row = run.first; row <= run.last; row++) {
      if (run.outlineLevel > 0) outline_levels.set(row, run.outlineLevel);
      if (run.isCollapsed) collapsed_rows.add(row);
      if (!has_height && !run.isHidden) continue;
      row_meta.push([
        row,
        {
          ...(has_height ? { height: ((run.height ?? 0) * 96) / 72 } : {}),
          ...(run.isHidden ? { hidden: true } : {}),
        },
      ]);
    }
  }

  return {
    rowMeta: row_meta,
    outlineLevels: outline_levels,
    collapsedRows: collapsed_rows,
    maxRow: max_row,
  };
}

const NO_ROOM: SheetRoom = { rows: 0, columns: 0 };

const room_to = ({ r1, c1 }: CellRect): SheetRoom => ({ rows: r1 + 1, columns: c1 + 1 });

interface PlacedRange {
  readonly start: CellPlace;
  readonly end: CellPlace;
}

interface CellPlace {
  readonly row: number;
  readonly col: number;
}

/** The areas of a rule, a list or a link: `ranges` are further ones after `range`. */
interface Placed {
  readonly range: PlacedRange;
  readonly ranges?: readonly PlacedRange[];
}

const areas_of = ({ range, ranges = [] }: Placed): PlacedRange[] => [range, ...ranges];

/**
 * The part of each that lies in `room`. The formulas of a rule belong to the first cell of its
 * `range`, so a rule that starts past the room is left out.
 */
function within_room<Kind extends Placed>(
  all: readonly Kind[],
  { rows, columns }: SheetRoom,
): Kind[] {
  const is_whole = ({ end }: PlacedRange) => end.row < rows && end.col < columns;
  const starts_inside = ({ start }: PlacedRange) => start.row < rows && start.col < columns;
  const cut = <Area extends PlacedRange>(area: Area): Area => ({
    ...area,
    end: { row: Math.min(area.end.row, rows - 1), col: Math.min(area.end.col, columns - 1) },
  });

  return all.flatMap((placed) => {
    if (areas_of(placed).every(is_whole)) return [placed];
    if (!starts_inside(placed.range)) return [];

    const more = placed.ranges?.filter(starts_inside).map(cut);
    return [{ ...placed, range: cut(placed.range), ...(more ? { ranges: more } : {}) }];
  });
}

/** What a sheet holds beside its cells, which `cells` has already read. */
export function parseSheet(
  packageFile: OpcPackage,
  reference: WorkbookSheetReference,
  cells: XlsxCells,
  place: number,
  styles: ParsedStyles,
  context: XlsxCodecContext,
  usage: ReaderResourceUsage,
  date1904: boolean,
): ParsedSheet {
  const part = reference.relationship.target;
  const markup = cells.takeMarkup(place);
  const root = parseXml(markup, part, context);
  assertXmlRoot(root, "worksheet", MAIN_NAMESPACES, part);
  const {
    rowMeta: row_meta,
    outlineLevels: outline_levels,
    collapsedRows: collapsed_rows,
    maxRow: row_maximum,
  } = sheet_rows(cells.rowRuns(place), context);
  const cell_count = cells.cellCounts()[place] ?? 0;
  const size = cell_count === 0 ? undefined : cells.sheetSizes()[place];
  let content: SheetRoom = { rows: size?.rows ?? 0, columns: size?.columns ?? 0 };
  const values_in = (area: CellRect) => valueCells(cells, place, area, styles);
  warnOldArrays(cells, place, reference.name, context);

  const dimension = xmlAttribute(
    xmlChild(root, "dimension") ?? {
      attributes: {},
      children: [],
      name: "",
      text: "",
    },
    "ref",
  );
  const claimed = dimension ? room_to(parseRange(dimension)) : NO_ROOM;
  assertResource(context, "maxRowsPerSheet", claimed.rows);
  assertResource(context, "maxColumnsPerSheet", claimed.columns);

  const columns = parseColumns(root, styles, context, reference.relationship.target);
  let set_columns = 0;
  for (const index of columns.keys()) set_columns = Math.max(set_columns, index + 1);
  const merge_collection = xmlChild(root, "mergeCells");
  const merge_elements = merge_collection ? xmlChildren(merge_collection, "mergeCell") : [];
  usage.merges += merge_elements.length;
  assertResource(context, "maxMerges", usage.merges);
  const merges = merge_elements.map((merge) => {
    const value = xmlAttribute(merge, "ref");
    if (!value) return readerFailure(`merge in ${reference.name} has no range`);
    const parsed = parseRange(value);
    content = roomFor(content, room_to(parsed));
    return parsed;
  });
  assertResource(context, "maxRowsPerSheet", content.rows);
  assertResource(context, "maxColumnsPerSheet", content.columns);

  const auto_filter = parseAutoFilter(root, context, reference.name);

  // Each sheetView belongs to the workbook window its workbookViewId names; Excel opens the
  // first window, so its view is the one the sheet shows.
  // https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.sheetview
  const views = xmlChildren(xmlChild(root, "sheetViews") ?? root, "sheetView");
  const view =
    views.find((candidate) => (xmlAttribute(candidate, "workbookViewId") ?? "0") === "0") ??
    views[0];
  const pane = view ? xmlChild(view, "pane") : undefined;
  const pane_state = pane ? xmlAttribute(pane, "state") : undefined;
  const frozen = pane && (pane_state === "frozen" || pane_state === "frozenSplit");
  const y_split = frozen ? Number(xmlAttribute(pane, "ySplit") ?? 0) : 0;
  const x_split = frozen ? Number(xmlAttribute(pane, "xSplit") ?? 0) : 0;
  const frozen_rows = Number.isInteger(y_split) && y_split > 0 ? y_split : 0;
  const frozen_cols = Number.isInteger(x_split) && x_split > 0 ? x_split : 0;
  assertResource(context, "maxRowsPerSheet", frozen_rows);
  assertResource(context, "maxColumnsPerSheet", frozen_cols);
  // The saved active cell: the selection of the pane that is active (the
  // only one without frozen panes), as Excel reads it.
  const active_pane = (pane && xmlAttribute(pane, "activePane")) ?? "topLeft";
  const selections = view ? xmlChildren(view, "selection") : [];
  const selection =
    selections.find(
      (candidate) => (xmlAttribute(candidate, "pane") ?? "topLeft") === active_pane,
    ) ?? selections[0];
  const active_reference = selection ? xmlAttribute(selection, "activeCell") : undefined;
  const active_cell = active_reference ? parseCellReference(active_reference) : undefined;
  // Excel's Tab Color, as an ARGB `rgb`; theme and indexed colors are not read.
  const sheet_properties = xmlChild(root, "sheetPr");
  const tab_color_element = sheet_properties ? xmlChild(sheet_properties, "tabColor") : undefined;
  const tab_color_argb = tab_color_element ? xmlAttribute(tab_color_element, "rgb") : undefined;
  const tab_color =
    tab_color_argb && /^[\dA-Fa-f]{8}$/u.test(tab_color_argb)
      ? `#${tab_color_argb.slice(2).toUpperCase()}`
      : undefined;
  const right_to_left = view !== undefined && xmlBoolean(xmlAttribute(view, "rightToLeft"));
  // `zoomScale` is the zoom of the view the sheet shows; Sheetwrite shows the Normal view.
  const view_kind = view ? xmlAttribute(view, "view") : undefined;
  const zoom_percent = Number(
    (view &&
      xmlAttribute(
        view,
        view_kind === undefined || view_kind === "normal" ? "zoomScale" : "zoomScaleNormal",
      )) ??
      FULL_ZOOM_PERCENT,
  );
  const zoom =
    Number.isInteger(zoom_percent) &&
    zoom_percent >= MIN_ZOOM_PERCENT &&
    zoom_percent <= MAX_ZOOM_PERCENT &&
    zoom_percent !== FULL_ZOOM_PERCENT
      ? zoom_percent / FULL_ZOOM_PERCENT
      : undefined;
  // A pane without a state is a split, as without frozen panes.
  const split_x = pane && !frozen ? Number(xmlAttribute(pane, "xSplit") ?? 0) : 0;
  const split_y = pane && !frozen ? Number(xmlAttribute(pane, "ySplit") ?? 0) : 0;
  const split_top_left_reference = pane ? xmlAttribute(pane, "topLeftCell") : undefined;
  const split_top_left = split_top_left_reference
    ? parseCellReference(split_top_left_reference)
    : undefined;
  const split: SheetSplit | undefined =
    (pane_state === undefined || pane_state === "split") &&
    split_x >= 0 &&
    split_y >= 0 &&
    split_x + split_y > 0
      ? {
          x: split_x / TWIPS_PER_PIXEL,
          y: split_y / TWIPS_PER_PIXEL,
          ...(split_top_left ? { topLeftCell: split_top_left } : {}),
        }
      : undefined;

  const validation_collection = xmlChild(root, "dataValidations");
  // Excel writes a rule over whole columns to the sheet's last row and does
  // not keep `<dimension>` in sync with its rules, so a rule grows the sheet
  // like the cells do and only clamps to the sheet limits.
  const last_row = context.limits.maxRowsPerSheet - 1;
  const last_col = context.limits.maxColumnsPerSheet - 1;
  const validations = validation_collection
    ? xmlChildren(validation_collection, "dataValidation")
        .flatMap((validation) => parseValidation(validation, context, reference.name, date1904))
        .flatMap((validation) => {
          const { start, end } = validation.range;
          if (start.row > last_row || start.col > last_col) {
            emitWarning(context, {
              code: "validation-loss",
              message: "Excel validation outside the sheet limits was dropped",
              sheet: reference.name,
            });
            return [];
          }
          const clamped = { row: Math.min(end.row, last_row), col: Math.min(end.col, last_col) };
          return [{ ...validation, range: { start, end: clamped } }];
        })
    : [];
  if (validations.length > MAX_VALIDATION_RULES) {
    emitWarning(context, {
      code: "validation-loss",
      message: `Excel data validation rule limit ${MAX_VALIDATION_RULES} was exceeded; later rules were dropped`,
      sheet: reference.name,
    });
    validations.length = MAX_VALIDATION_RULES;
  }
  const conditional_formats = parseConditionalFormats(
    root,
    styles,
    reference.name,
    context,
    reference.relationship.target,
  );
  const sort_state = parseSortState(root, styles, context, reference.name);

  const relationships = packageFile.relationships(reference.relationship.target);
  const hyperlink_collection = xmlChild(root, "hyperlinks");
  const hyperlinks = parseHyperlinks(hyperlink_collection, relationships, reference.name, context);
  for (const [index, hyperlink] of hyperlinks.entries()) {
    if (hyperlink.display !== undefined) continue;
    const { row, col } = hyperlink.range.start;
    const [cell] = values_in({ r0: row, c0: col, r1: row, c1: col });
    if (cell?.value.kind !== "literal" || cell.value.value === null) continue;
    const display = String(cell.value.value);
    if (display.length > MAX_HYPERLINK_DISPLAY_LENGTH) continue;
    hyperlinks[index] = { ...hyperlink, display };
  }
  let ruled = NO_ROOM;
  for (const placed of [...hyperlinks, ...conditional_formats, ...validations]) {
    for (const { end } of areas_of(placed)) {
      ruled = roomFor(ruled, { rows: end.row + 1, columns: end.col + 1 });
    }
  }
  assertResource(context, "maxRowsPerSheet", ruled.rows);
  assertResource(context, "maxColumnsPerSheet", ruled.columns);

  const comments = parseComments(
    packageFile,
    reference.relationship.target,
    relationships,
    context,
  );
  const tables = parseTables(packageFile, root, relationships, reference.name, context, styles);
  for (const { range } of tables) {
    content = roomFor(content, { rows: range.end.row + 1, columns: range.end.col + 1 });
  }

  // Excel freezes panes past the used range, as on an empty sheet with its top row frozen.
  content = roomFor(content, { rows: frozen_rows, columns: Math.max(1, frozen_cols) });
  const wanted = [ruled, { rows: 0, columns: set_columns }, { rows: row_maximum + 1, columns: 0 }];
  let room = content;
  for (const lines of wanted) room = roomWithin(room, lines, context);
  const all = wanted.reduce(roomFor, content);
  if (room.rows < all.rows || room.columns < all.columns) {
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The sheet has room for ${room.rows} rows and ${room.columns} columns. Sizes, formats and rules of empty cells after them were left out`,
      sheet: reference.name,
    });
  }
  // The file's own claim can be wrong, so it never costs anything else its place.
  const with_claimed = roomWithin(room, claimed, context);
  if (with_claimed.rows >= claimed.rows && with_claimed.columns >= claimed.columns) {
    room = with_claimed;
  }
  // Excel stores the rows an AutoFilter hides, the sheet's or a table's, as
  // hidden rows; a table's filters only its data rows, below the header.
  const filter_ranges: CellRect[] = tables.flatMap((table) =>
    table.headerRow &&
    (table.filterColumns.length > 0 ||
      table.autoFilter?.children.some(
        (child) => child.name === "filterColumn" && child.children.length > 0,
      ))
      ? [
          {
            r0: table.range.start.row,
            c0: table.range.start.col,
            r1: table.range.end.row - (table.totalsRow ? 1 : 0),
            c1: table.range.end.col,
          },
        ]
      : [],
  );
  if (auto_filter && auto_filter.columns.length > 0) filter_ranges.push(auto_filter.range);
  const has_row = (row: number) => row < room.rows;
  const kept_row_meta = row_meta.filter(([row]) => has_row(row));
  const shown_row_meta =
    filter_ranges.length > 0 ? rowMetaShownByFilter(kept_row_meta, filter_ranges) : kept_row_meta;
  const hidden_outline_rows = new Set(
    shown_row_meta.filter(([, metadata]) => metadata.hidden).map(([row]) => row),
  );
  const kept_levels = new Map([...outline_levels].filter(([row]) => has_row(row)));
  const row_groups = outline_row_groups(kept_levels, collapsed_rows, hidden_outline_rows);
  for (const relationship of relationships) {
    if (
      ["comments", "vmlDrawing", "hyperlink", "table"].some((kind) =>
        relationshipTypeMatches(relationship.type, kind),
      ) ||
      isRetainedRelationship("sheet", relationship.type)
    ) {
      continue;
    }
    if (relationship.external) continue;
    const kind = relationship.type.slice(relationship.type.lastIndexOf("/") + 1);
    emitWarning(context, {
      code: relationshipTypeMatches(relationship.type, "externalLink")
        ? "external-relationship"
        : "unsupported-feature",
      message: `Unsupported worksheet relationship ${kind} was dropped`,
      sheet: reference.name,
      part: relationship.target,
    });
  }

  return {
    name: reference.name,
    state: reference.state,
    part: reference.relationship.target,
    place,
    cellCount: cell_count,
    valuesIn: values_in,
    rowCount: room.rows,
    columnCount: room.columns,
    columns,
    rowMeta: shown_row_meta,
    merges,
    rowGroups: row_groups,
    ...(frozen_rows > 0 ? { frozenRows: frozen_rows } : {}),
    ...(frozen_cols > 0 ? { frozenCols: frozen_cols } : {}),
    ...(active_cell ? { activeCell: active_cell } : {}),
    ...(zoom !== undefined ? { zoom } : {}),
    ...(right_to_left ? { rightToLeft: true } : {}),
    ...(split ? { split } : {}),
    ...(tab_color ? { tabColor: tab_color } : {}),
    validations: within_room(validations, room),
    conditionalFormats: within_room(conditional_formats, room),
    ...(sort_state ? { sortState: sort_state } : {}),
    ...(auto_filter ? { autoFilter: auto_filter } : {}),
    notes: comments.comments,
    hyperlinks: within_room(hyperlinks, room),
    hasUnsupportedValidation: Boolean(validation_collection && validations.length === 0),
    tables,
    hasConditionalFormatting: hasConditionalFormats(root),
    spillHolders: cells.spillHolders(place),
    hasRowOutlines: outline_levels.size > 0,
    hasProtection: Boolean(xmlChild(root, "sheetProtection")),
    beginsAsMetadata:
      reference.name.startsWith(META_STEM) &&
      new TextDecoder().decode(markup).includes(`>${metadataSheetHead(cell_count)}<sheetData`),
    hasValidationCollection: Boolean(validation_collection),
    hasComments: comments.present,
    hasHyperlinks: hyperlink_collection !== undefined,
  };
}
