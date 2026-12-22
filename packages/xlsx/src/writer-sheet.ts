import type {
  CellValue,
  DataValidationOperand,
  DataValidationRule,
  Range,
  SheetSnapshot,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import {
  cellA1,
  rangeA1,
  type XlsxRelationship,
  type XlsxRowRun,
  type XlsxSheetParts,
} from "@sheetwrite/core/codec";

import { areaA1 } from "./cell-reference.js";
import type { SheetCharts } from "./chart-write.js";
import { DRAWING_REL } from "./chart-xml.js";
import { type DrawingObject, drawingParts, freePartName } from "./drawing-write.js";
import {
  columnWidthCharacters,
  FULL_ZOOM_PERCENT,
  MAIN_NS,
  RELATIONSHIPS_NS,
  TWIPS_PER_PIXEL,
} from "./format.js";
import { type ContentTypeOverride, RelationshipNames, relationshipsXml } from "./opc.js";
import type { SheetSlicerWrite } from "./pivot-slicers.js";
import { QUERY_TABLE_REL, queryTablePart } from "./query-table.js";
import {
  assertResource,
  boundedErrorText,
  checkAbort,
  emitWarning,
  type XlsxCodecContext,
} from "./resources.js";
import { slicerListExtensions } from "./slicers.js";
import { StylesRegistry } from "./styles.js";
import { autoFilterXml } from "./writer-autofilter.js";
import { quotedSheet } from "./writer-cells.js";
import { conditionalFormatsXml } from "./writer-conditional.js";
import { appendTableRule, sortStateFits, tableXml } from "./writer-tables.js";
import type { AbsoluteCell, WorkbookWriteHook, ExtraRelationship } from "./writer.js";
import { encodeXstring, escapeXml, XmlBuffer } from "./xml.js";
import { type ZipPart } from "./zip.js";

interface SheetTablePart {
  readonly part: string;
  readonly xml: Uint8Array;
  /** The table's queryTable part and its relationships, when a saved query fills it. */
  readonly queryTable?: {
    readonly part: string;
    readonly xml: Uint8Array;
    readonly rels: Uint8Array;
    /** The queryTable's name, which a hidden defined name gives the table's range. */
    readonly name: string;
    readonly range: Range;
  };
}

/** The parts that belong to a sheet. */
interface SheetPartsBeside {
  readonly comments: Uint8Array | undefined;
  readonly vml: Uint8Array | undefined;
  readonly chartParts: readonly ZipPart[];
  readonly chartOverrides: readonly ContentTypeOverride[];
  readonly tables: readonly SheetTablePart[];
}

interface SheetAttachments extends SheetPartsBeside {
  readonly relationships: readonly XlsxRelationship[];
  readonly extensions: readonly string[];
}

export interface SheetDescription extends SheetPartsBeside {
  readonly parts: XlsxSheetParts;
}

/**
 * The chart parts of a worksheet, given the names of the parts the export
 * keeps. The chart writer loads only for workbooks with charts, so a sheet of
 * a workbook without them has none.
 */
export type SheetChartWriter = (keptParts: ReadonlySet<string>) => SheetCharts | undefined;

/** As many characters as Excel lets a cell hold. */
const NOTE_LENGTH_MAX = 32_767;

const COMMENTS_REL = `${RELATIONSHIPS_NS}/comments`;
const VML_REL = `${RELATIONSHIPS_NS}/vmlDrawing`;
const TABLE_REL = `${RELATIONSHIPS_NS}/table`;
const HYPERLINK_REL = `${RELATIONSHIPS_NS}/hyperlink`;

function comments_xml(sheet: SheetSnapshot, context: XlsxCodecContext): Uint8Array {
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  xml.append(
    `<comments xmlns="${MAIN_NS}"><authors><author>Sheetwrite</author></authors><commentList>`,
  );
  for (const note of sheet.notes ?? []) {
    xml.append(
      `<comment ref="${cellA1(note.addr.row, note.addr.col)}" authorId="0"><text><r><t xml:space="preserve">`,
    );
    const { row, col } = note.addr;
    if (note.text.length > NOTE_LENGTH_MAX) {
      emitWarning(context, {
        code: "unsupported-feature",
        message: `The note on ${cellA1(row, col)} was cut to the ${NOTE_LENGTH_MAX} characters that Excel allows`,
        sheet: sheet.name,
      });
    }
    xml.appendText(note.text.slice(0, NOTE_LENGTH_MAX));
    xml.append("</t></r></text></comment>");
  }
  xml.append("</commentList></comments>");
  return xml.finish();
}

function comments_vml(sheet: SheetSnapshot, context: XlsxCodecContext): Uint8Array {
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8"?>');
  xml.append(
    '<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>',
  );
  for (const [index, note] of (sheet.notes ?? []).entries()) {
    // A shown note is visible in the shape's style and says so in its client
    // data, as Excel writes it.
    const visible = note.visible === true;
    xml.append(
      `<v:shape id="_x0000_s${1025 + index}" type="#_x0000_t202" style="position:absolute;margin-left:80pt;margin-top:5pt;width:108pt;height:59.25pt;z-index:${index + 1};visibility:${visible ? "visible" : "hidden"}" fillcolor="#ffffe1" o:insetmode="auto"><v:fill color2="#ffffe1"/><v:shadow on="t" color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto"><div style="text-align:left"/></v:textbox><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:AutoFill>False</x:AutoFill><x:Row>${note.addr.row}</x:Row><x:Column>${note.addr.col}</x:Column>${visible ? "<x:Visible/>" : ""}</x:ClientData></v:shape>`,
    );
  }
  xml.append("</xml>");
  return xml.finish();
}

function validation_xml(
  rule: DataValidationRule,
  context: XlsxCodecContext,
  sheet: string,
): string | null {
  const condition = rule.condition;
  // XLSX keeps a validation formula without its leading `=`.
  const formula_text = (formula: string): string => formula.slice(1);
  const operand_text = (operand: DataValidationOperand): string =>
    typeof operand === "number" ? String(operand) : formula_text(operand);
  let type: string;
  let operator = "";
  let formulas: string[];
  if (condition.kind === "any") {
    type = "none";
    formulas = [];
  } else if (condition.kind === "custom") {
    type = "custom";
    formulas = [formula_text(condition.formula)];
  } else if (condition.kind === "list" && "source" in condition) {
    type = "list";
    formulas = [formula_text(condition.source)];
  } else if (condition.kind === "list" || condition.kind === "checkbox") {
    const values =
      condition.kind === "list"
        ? condition.values
        : [condition.checkedValue ?? true, condition.uncheckedValue ?? false];
    const text_values = values.map((value) =>
      value === null ? "" : typeof value === "boolean" ? (value ? "TRUE" : "FALSE") : String(value),
    );
    if (text_values.some((value) => /[,\r\n]/.test(value))) return null;
    const list = text_values.join(",").replaceAll('"', '""');
    if (Array.from(list).length + 2 > 255) return null;
    type = "list";
    formulas = [`"${list}"`];
  } else {
    type = condition.kind === "number" ? (condition.integer ? "whole" : "decimal") : condition.kind;
    const comparison = condition.comparison;
    if (!comparison) return null;
    operator = comparison.operator;
    formulas = ("value" in comparison ? [comparison.value] : [comparison.min, comparison.max]).map(
      operand_text,
    );
  }
  const texts = [
    ["error", rule.helpText, 255],
    ["errorTitle", rule.errorTitle, 32],
    ["promptTitle", rule.inputTitle, 32],
    ["prompt", rule.inputMessage, 255],
  ] as const;
  const text_attributes: string[] = [];
  for (const [attribute, text, max_length] of texts) {
    if (!text) continue;
    if (Array.from(text).length > max_length) {
      emitWarning(context, {
        code: "validation-loss",
        message: `Validation rule "${rule.id}" ${attribute} exceeded ${max_length} characters and was omitted from native XLSX`,
        sheet,
      });
      continue;
    }
    text_attributes.push(`${attribute}="${escapeXml(encodeXstring(text))}"`);
  }
  const error_style = rule.errorStyle ?? (rule.policy === "warn" ? "warning" : "stop");
  const attributes = [
    `type="${type}"`,
    ...(operator ? [`operator="${operator}"`] : []),
    `sqref="${areaA1(rule.range)}"`,
    `allowBlank="${rule.allowBlank === false ? 0 : 1}"`,
    // Excel's showDropDown means the opposite: 1 hides the in-cell dropdown.
    ...(condition.kind === "list" && rule.inCellDropdown === false ? ['showDropDown="1"'] : []),
    `showInputMessage="${rule.showInputMessage === false ? 0 : 1}"`,
    `showErrorMessage="${rule.policy === "allow" ? 0 : 1}"`,
    // Stop is the schema default, so Excel writes the style only when it is another.
    ...(error_style === "stop" ? [] : [`errorStyle="${error_style}"`]),
    ...text_attributes,
  ].join(" ");
  return `<dataValidation ${attributes}>${formulas.map((formula, index) => `<formula${index + 1}>${escapeXml(encodeXstring(String(formula)))}</formula${index + 1}>`).join("")}</dataValidation>`;
}

export function sheetRows(sheet: SheetSnapshot) {
  const by_row = new Map<number, AbsoluteCell[]>();
  // Blocks list their cells row by row, so most cells join the previous cell's row.
  let last_row = -1;
  let row_cells: AbsoluteCell[] = [];
  for (const block of sheet.cells) {
    for (const source of block.cells) {
      const row = block.startRow + source.rowOffset;
      const col = block.startCol + source.colOffset;
      if (row < 0 || row >= sheet.rowCount || col < 0 || col >= sheet.columns.length) continue;
      if (row !== last_row) {
        last_row = row;
        const known = by_row.get(row);
        row_cells = known ?? [];
        if (known === undefined) by_row.set(row, row_cells);
      }
      row_cells.push({ row, col, source });
    }
  }
  return by_row;
}

interface WorksheetOutlines {
  readonly outlineLevels: ReadonlyMap<number, number>;
  readonly collapsedOutlineRows: ReadonlySet<number>;
  readonly collapsedSummaries: ReadonlySet<number>;
}

function sheet_outlines(sheet: SheetSnapshot, context: XlsxCodecContext): WorksheetOutlines {
  const outline_levels = new Map<number, number>();
  const collapsed_outline_rows = new Set<number>();
  const collapsed_summaries = new Set<number>();
  const outline_span = (sheet.rowGroups ?? []).reduce(
    (total, group) => total + (group.end - group.start + 1),
    0,
  );
  assertResource(context, "maxEntryUncompressedBytes", outline_span * 24);
  for (const group of sheet.rowGroups ?? []) {
    for (let row = group.start; row <= group.end; row++) {
      outline_levels.set(row, Math.min(7, (outline_levels.get(row) ?? 0) + 1));
      if (group.collapsed) collapsed_outline_rows.add(row);
    }
    if (group.collapsed && group.end + 1 < sheet.rowCount) {
      collapsed_summaries.add(group.end + 1);
    }
  }
  return {
    outlineLevels: outline_levels,
    collapsedOutlineRows: collapsed_outline_rows,
    collapsedSummaries: collapsed_summaries,
  };
}

function sheet_properties(sheet: SheetSnapshot): string {
  // `<tabColor>` comes before `<outlinePr>` in `<sheetPr>`.
  const tab_color =
    sheet.tabColor && /^#[\dA-Fa-f]{6}$/u.test(sheet.tabColor)
      ? `<tabColor rgb="FF${sheet.tabColor.slice(1).toUpperCase()}"/>`
      : "";
  const outline = sheet.rowGroups?.length ? '<outlinePr summaryBelow="1"/>' : "";
  return tab_color || outline ? `<sheetPr>${tab_color}${outline}</sheetPr>` : "";
}

/** Appends the elements from `<dimension>` to `<cols>`. */
function append_sheet_views(xml: XmlBuffer, sheet: SheetSnapshot, styles: StylesRegistry): void {
  const max_row = Math.max(1, sheet.rowCount);
  const max_col = Math.max(0, sheet.columns.length - 1);
  xml.append(`<dimension ref="A1:${cellA1(max_row - 1, max_col)}"/>`);
  const zoom_percent =
    sheet.zoom === undefined ? undefined : Math.round(sheet.zoom * FULL_ZOOM_PERCENT);
  const zoom =
    zoom_percent === undefined || zoom_percent === FULL_ZOOM_PERCENT
      ? ""
      : ` zoomScale="${zoom_percent}" zoomScaleNormal="${zoom_percent}"`;
  xml.append(
    `<sheetViews><sheetView${sheet.rightToLeft ? ' rightToLeft="1"' : ""}${zoom} workbookViewId="0">`,
  );
  const frozen = (sheet.frozenRows ?? 0) > 0 || (sheet.frozenCols ?? 0) > 0;
  // Frozen panes take the split's place, as Excel keeps one or the other.
  const split = frozen ? undefined : sheet.split;
  const split_x = split ? Math.round(split.x * TWIPS_PER_PIXEL) : 0;
  const split_y = split ? Math.round(split.y * TWIPS_PER_PIXEL) : 0;
  const rows_pane = frozen ? Boolean(sheet.frozenRows) : split_y > 0;
  const cols_pane = frozen ? Boolean(sheet.frozenCols) : split_x > 0;
  const has_pane = rows_pane || cols_pane;
  const active_pane =
    rows_pane && cols_pane ? "bottomRight" : rows_pane ? "bottomLeft" : "topRight";
  if (frozen) {
    const top_left = cellA1(sheet.frozenRows ?? 0, sheet.frozenCols ?? 0);
    xml.append(
      `<pane${sheet.frozenCols ? ` xSplit="${sheet.frozenCols}"` : ""}${sheet.frozenRows ? ` ySplit="${sheet.frozenRows}"` : ""} topLeftCell="${top_left}" activePane="${active_pane}" state="frozen"/>`,
    );
  } else if (has_pane) {
    // Excel writes a split without a state, which defaults to `split`.
    const top_left = split?.topLeftCell;
    xml.append(
      `<pane${split_x ? ` xSplit="${split_x}"` : ""}${split_y ? ` ySplit="${split_y}"` : ""}${top_left ? ` topLeftCell="${cellA1(top_left.row, top_left.col)}"` : ""} activePane="${active_pane}"/>`,
    );
  }
  // The saved active cell, as Excel writes it: in the active pane when the window has panes.
  if (sheet.activeCell) {
    const active = cellA1(sheet.activeCell.row, sheet.activeCell.col);
    xml.append(
      `<selection${has_pane ? ` pane="${active_pane}"` : ""} activeCell="${active}" sqref="${active}"/>`,
    );
  }
  xml.append(
    `</sheetView></sheetViews><sheetFormatPr defaultRowHeight="${styles.metrics.rowHeight}"/>`,
  );
  if (sheet.columns.length > 0) {
    xml.append("<cols>");
    for (const [index, column] of sheet.columns.entries()) {
      // The stored character width includes OOXML's five-pixel padding.
      const width = columnWidthCharacters(column.width, styles.metrics.digitWidth);
      // Only a column whose number format is `@` gets Excel's Text format:
      // in Excel it turns everything typed there into text, formulas too. A
      // `text` column without one is General, and the metadata keeps its type.
      const number_format = column.cellStyle?.numberFormat ?? column.numberFormat;
      const style_id = styles.register(column.cellStyle, number_format);
      xml.append(
        `<col min="${index + 1}" max="${index + 1}" width="${width}" customWidth="1"${column.visible === false ? ' hidden="1"' : ""}${style_id ? ` style="${style_id}"` : ""}/>`,
      );
    }
    xml.append("</cols>");
  }
}

/** Appends the sheet's format elements; returns its conditional formats' x14 extension, if any. */
function append_sheet_formats(
  xml: XmlBuffer,
  sheet: SheetSnapshot,
  styles: StylesRegistry,
  context: XlsxCodecContext,
  sheet_number: number,
): string {
  const max_row = Math.max(1, sheet.rowCount);
  const max_col = Math.max(0, sheet.columns.length - 1);
  if (sheet.autoFilter) xml.append(autoFilterXml(sheet, sheet.autoFilter));
  if (sheet.sortKeys?.length && sheet.rowCount > 0) {
    const reference = `A1:${cellA1(max_row - 1, max_col)}`;
    xml.append(`<sortState ref="${reference}">`);
    for (const key of sheet.sortKeys) {
      xml.append(
        `<sortCondition ref="${cellA1(0, key.col)}:${cellA1(max_row - 1, key.col)}"${key.ascending ? "" : ' descending="1"'}/>`,
      );
    }
    xml.append("</sortState>");
  } else if (sheet.sortState) {
    if (sortStateFits(sheet.sortState, sheet.rowCount, sheet.columns.length)) {
      appendTableRule(xml, sheet.sortState, styles);
    } else {
      emitWarning(context, {
        code: "unsupported-feature",
        message:
          "The imported worksheet sortState refers to cells outside the sheet and was dropped",
        sheet: sheet.name,
      });
    }
  }
  if (sheet.merges?.length) {
    xml.append(`<mergeCells count="${sheet.merges.length}">`);
    for (const merge of sheet.merges) {
      xml.append(`<mergeCell ref="${cellA1(merge.r0, merge.c0)}:${cellA1(merge.r1, merge.c1)}"/>`);
    }
    xml.append("</mergeCells>");
  }
  const conditional = conditionalFormatsXml(sheet, styles, context, sheet_number);
  xml.append(conditional.sheet);
  if (sheet.validationRules?.length) {
    const validations: string[] = [];
    for (const rule of sheet.validationRules) {
      const encoded = validation_xml(rule, context, sheet.name);
      if (encoded) validations.push(encoded);
      else
        emitWarning(context, {
          code: "validation-loss",
          message: `Validation rule "${rule.id}" is preserved in Sheetwrite metadata but cannot be encoded as an unambiguous 255-character inline validation`,
          sheet: sheet.name,
        });
    }
    if (validations.length > 0)
      xml.append(
        `<dataValidations count="${validations.length}">${validations.join("")}</dataValidations>`,
      );
  }
  if (sheet.protectedRanges?.length) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "Host-resolved protected ranges are authorization callbacks, while Excel locked cells are static editing hints; emitting sheetProtection would falsely deny or grant access, so ranges remain in Sheetwrite metadata",
      sheet: sheet.name,
    });
  }
  if (sheet.filters?.length && !sheet.autoFilter) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "View filters without an AutoFilter filter every row, and an Excel autoFilter always keeps a header row; native emission would change which rows are filtered, so the filters remain in Sheetwrite metadata",
      sheet: sheet.name,
    });
  }
  return conditional.extension;
}

function append_sheet_relationships(
  xml: XmlBuffer,
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  styles: StylesRegistry,
  context: XlsxCodecContext,
  sheet_number: number,
  table_start_id: number,
  hook: WorkbookWriteHook | undefined,
  pivot_relationships: readonly ExtraRelationship[],
  write_charts: SheetChartWriter | undefined,
  slicers: SheetSlicerWrite | undefined,
  pictures: readonly DrawingObject[],
  by_row: ReadonlyMap<number, readonly AbsoluteCell[]>,
): SheetAttachments {
  let comments: Uint8Array | undefined;
  let vml: Uint8Array | undefined;
  const relationships = new RelationshipNames(`xl/worksheets/sheet${sheet_number}.xml`);
  let legacy_drawing_id: string | undefined;
  if (sheet.notes?.length) {
    relationships.add({ type: COMMENTS_REL, target: `../comments${sheet_number}.xml` });
    legacy_drawing_id = relationships.add({
      type: VML_REL,
      target: `../drawings/vmlDrawing${sheet_number}.vml`,
    });
    comments = comments_xml(sheet, context);
    vml = comments_vml(sheet, context);
  }
  const hyperlink_elements: string[] = [];
  const linked_ranges = (sheet.hyperlinks ?? []).flatMap((hyperlink) =>
    hyperlink.ranges.map((range) => ({ hyperlink, range })),
  );
  for (const { hyperlink, range } of linked_ranges) {
    const source = rangeA1(range.start, range.end);
    const display =
      hyperlink.display === undefined
        ? ""
        : ` display="${escapeXml(encodeXstring(hyperlink.display))}"`;
    if (hyperlink.target.kind === "external") {
      const relationship_id = relationships.add({
        type: HYPERLINK_REL,
        target: hyperlink.target.url,
        external: true,
      });
      hyperlink_elements.push(`<hyperlink ref="${source}" r:id="${relationship_id}"${display}/>`);
      continue;
    }
    if (hyperlink.target.kind === "broken") {
      hyperlink_elements.push(`<hyperlink ref="${source}" location="#REF!"${display}/>`);
      continue;
    }
    const internal_target = hyperlink.target;
    const target_sheet = snapshot.sheets.find(
      (candidate) => candidate.id === internal_target.range.sheet,
    );
    if (!target_sheet) {
      throw new TypeError(
        boundedErrorText(
          `Sheetwrite: hyperlink ${hyperlink.id} references missing sheet ${internal_target.range.sheet}`,
        ),
      );
    }
    const location = `${quotedSheet(target_sheet.name)}!${rangeA1(internal_target.range.start, internal_target.range.end)}`;
    hyperlink_elements.push(
      `<hyperlink ref="${source}" location="${escapeXml(encodeXstring(location))}"${display}/>`,
    );
  }
  if (hyperlink_elements.length > 0) {
    xml.append(`<hyperlinks>${hyperlink_elements.join("")}</hyperlinks>`);
  }
  const sheet_hook = hook?.sheet?.(sheet, {
    sheetNumber: sheet_number,
    name: `xl/worksheets/sheet${sheet_number}.xml`,
    firstTableId: table_start_id,
  });
  const extra_ids = (sheet_hook?.relationships ?? []).map((extra) => relationships.add(extra));
  // Pivot tables have no worksheet element; Excel finds them through relationships.
  for (const relationship of pivot_relationships) relationships.add(relationship);
  const slicer_ids = (slicers?.relationships ?? []).map((extra) => relationships.add(extra));
  // Kept parts may use any name, including the ones generated for charts here.
  const kept_parts = new Set(
    sheet.charts?.length
      ? (hook?.contentTypeOverrides ?? []).map((override) => override.part.toLowerCase())
      : [],
  );
  const charts = write_charts?.(kept_parts);
  const chart_parts: ZipPart[] = charts?.parts ?? [];
  const chart_overrides: ContentTypeOverride[] = charts?.overrides ?? [];
  // Pictures, charts and slicer and timeline shapes share one drawing, in
  // the order Sheetwrite draws them: pictures under charts under slicers.
  const drawn = [...pictures, ...(charts?.charts ?? []), ...(slicers?.shapes ?? [])];
  if (drawn.length > 0 && !hook?.appendDrawingObjects?.(sheet, drawn)) {
    const drawing_part = freePartName(`xl/drawings/sheetwrite-drawing${sheet_number}`, kept_parts);
    const drawing = drawingParts(drawing_part, drawn, context);
    chart_parts.push(...drawing.parts);
    chart_overrides.push(drawing.override);
    const id = relationships.add({ type: DRAWING_REL, target: `/${drawing_part}` });
    // CT_Worksheet places `<drawing>` after `<hyperlinks>` and before `<legacyDrawing>`.
    xml.append(`<drawing r:id="${id}"/>`);
  }
  xml.append(sheet_hook?.beforeLegacyDrawing?.(extra_ids) ?? "");
  if (legacy_drawing_id) xml.append(`<legacyDrawing r:id="${legacy_drawing_id}"/>`);
  const table_relationship_ids: string[] = [];
  const tables = (sheet.tables ?? []).map((table, index) => {
    const native_id = table_start_id + index;
    table_relationship_ids.push(
      relationships.add({ type: TABLE_REL, target: `../tables/table${native_id}.xml` }),
    );
    const binding = hook?.queryTable?.(table);
    const query_table = binding && queryTablePart(table, native_id, binding);
    return {
      part: `xl/tables/table${native_id}.xml`,
      xml: tableXml(
        table,
        native_id,
        sheet,
        context,
        styles,
        query_table?.fieldIds,
        by_row.get(table.range.end.row) ?? [],
      ),
      ...(query_table
        ? {
            queryTable: {
              part: `xl/queryTables/queryTable${native_id}.xml`,
              xml: query_table.xml,
              name: query_table.name,
              range: table.range,
              rels: relationshipsXml(
                [
                  {
                    id: "rId1",
                    type: QUERY_TABLE_REL,
                    target: `../queryTables/queryTable${native_id}.xml`,
                  },
                ],
                context,
              ),
            },
          }
        : {}),
    };
  });
  if (tables.length > 0) {
    xml.append(`<tableParts count="${tables.length}">`);
    for (const relationship_id of table_relationship_ids) {
      xml.append(`<tablePart r:id="${relationship_id}"/>`);
    }
    xml.append("</tableParts>");
  }
  return {
    relationships: relationships.listed,
    comments,
    vml,
    tables,
    chartParts: chart_parts,
    chartOverrides: chart_overrides,
    extensions: slicerListExtensions("sheet", [
      sheet_hook?.slicerLists?.(extra_ids),
      slicers?.lists(slicer_ids),
    ]),
  };
}

/** The rows with settings of their own, equal ones below each other as one run. */
function row_runs(
  sheet: SheetSnapshot,
  outlines: WorksheetOutlines,
  filtered: ReadonlySet<number>,
): XlsxRowRun[] {
  const settings = new Map(sheet.rowMeta ?? []);
  const rows = new Set([
    ...settings.keys(),
    ...outlines.outlineLevels.keys(),
    ...outlines.collapsedSummaries,
    ...filtered,
  ]);

  const runs: XlsxRowRun[] = [];
  for (const row of [...rows].sort((left, right) => left - right)) {
    const { height, hidden } = settings.get(row) ?? {};
    const run: XlsxRowRun = {
      first: row,
      last: row,
      height: height === undefined ? undefined : (height * 72) / 96,
      hasOwnHeight: height !== undefined,
      isHidden: hidden === true || outlines.collapsedOutlineRows.has(row) || filtered.has(row),
      outlineLevel: outlines.outlineLevels.get(row) ?? 0,
      isCollapsed: outlines.collapsedSummaries.has(row),
    };
    const above = runs.at(-1);
    const continues =
      above?.last === row - 1 &&
      above.height === run.height &&
      above.isHidden === run.isHidden &&
      above.outlineLevel === run.outlineLevel &&
      above.isCollapsed === run.isCollapsed;
    if (continues) runs[runs.length - 1] = { ...run, first: above.first };
    else runs.push(run);
  }
  return runs;
}

/** What `describeSheet` needs besides the sheet itself. */
export interface SheetSources {
  readonly styles: StylesRegistry;
  readonly context: XlsxCodecContext;
  readonly sheetNumber: number;
  readonly tableStartId: number;
  readonly hook: WorkbookWriteHook | undefined;
  readonly pivotRelationships: readonly ExtraRelationship[] | undefined;
  /** Writes the sheet's charts, with the points of each chart cached in its part. */
  readonly writeCharts: SheetChartWriter | undefined;
  /** The rows that AutoFilters hide, which Excel stores hidden. */
  readonly filteredRows: readonly number[] | undefined;
  /** The sheet's slicers and timelines written as Excel parts. */
  readonly slicers: SheetSlicerWrite | undefined;
  /** The sheet's pictures, in drawing order, drawn under its charts. */
  readonly pictures: readonly DrawingObject[];
}

/** All of a sheet but its cells. */
export function describeSheet(
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  sources: SheetSources,
): SheetDescription {
  const { styles, context, sheetNumber: sheet_number } = sources;
  const outlines = sheet_outlines(sheet, context);
  const before = new XmlBuffer(context);
  append_sheet_views(before, sheet, styles);

  const after = new XmlBuffer(context);
  const conditional_extension = append_sheet_formats(after, sheet, styles, context, sheet_number);
  const { extensions, relationships, ...attachments } = append_sheet_relationships(
    after,
    snapshot,
    sheet,
    styles,
    context,
    sheet_number,
    sources.tableStartId,
    sources.hook,
    sources.pivotRelationships ?? [],
    sources.writeCharts,
    sources.slicers,
    sources.pictures,
    sheetRows(sheet),
  );

  return {
    ...attachments,
    parts: {
      name: sheet.name,
      visibility: sheet.visibility ?? "visible",
      rows: row_runs(sheet, outlines, new Set(sources.filteredRows)),
      properties: sheet_properties(sheet),
      beforeCells: before.text(),
      afterCells: after.text(),
      // Excel writes the conditional formats' extension before slicers and timelines.
      extensions: [conditional_extension, ...extensions].join(""),
      relationships,
    },
  };
}
