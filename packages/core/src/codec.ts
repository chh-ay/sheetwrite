/**
 * Plumbing for Sheetwrite's own codecs, such as `@sheetwrite/xlsx`. An
 * `internal` entry point: no compatibility promise, not for applications.
 *
 * It re-exports the values a codec needs from the modules that define them, so
 * loading a codec does not load the grid and the rest of the main entry point.
 *
 * @packageDocumentation
 */

export { addSnapshotCells } from "./add-snapshot-cells.js";
export { cellA1, colToA1, labelToCol, rangeA1 } from "./a1.js";
export { CELL_ERROR_CODES } from "./cell-error.js";
export { isWorkbookFontFamily } from "./workbook-font.js";
export {
  CHART_AUTOMATIC_AXIS_TITLE_POINTS,
  CHART_AUTOMATIC_GAP_WIDTH,
  CHART_AUTOMATIC_HOLE_SIZE,
  CHART_AUTOMATIC_LEGEND,
  CHART_AUTOMATIC_LINE_POINTS,
  CHART_AUTOMATIC_MARKER_BORDER_POINTS,
  CHART_AUTOMATIC_MARKER_POINTS,
  CHART_AUTOMATIC_OVERLAP,
  CHART_AUTOMATIC_SLICE_BORDER_POINTS,
  CHART_AUTOMATIC_STACKED_GAP_WIDTH,
  CHART_AUTOMATIC_STACKED_OVERLAP,
  CHART_AUTOMATIC_TEXT_POINTS,
  CHART_AUTOMATIC_TITLE_POINTS,
} from "./chart-automatic.js";
export {
  CHART_PALETTES,
  chartFitsSheets,
  chartLegendOrder,
  type ChartPlot,
  chartPlots,
  chartSeriesKind,
  chartSourceRanges,
  isChartLiteral,
  isComboChart,
  MAX_CHART_POINTS,
  MAX_CHARTS_PER_SHEET,
  sanitizeChartDefinition,
} from "./chart-definition.js";
export {
  chartCssColor,
  type ChartPaletteColor,
  chartPaletteColor,
  chartPaletteCss,
  chartPaletteStyle,
  setChartThemeColors,
} from "./chart-palette.js";
export {
  conditionalPredicateProblem,
  iconSetSize,
  isVisualPredicate,
  mapPredicateFormulas,
  MAX_CONDITIONAL_FORMAT_AREAS,
  MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH,
  MAX_CONDITIONAL_FORMAT_RULES,
  ruleAreas,
} from "./conditional-format.js";
export { predicateFormula } from "./conditional-formulas.js";
export { dateToSerial, serialToDate } from "./date-serial.js";
export {
  type GroupItem,
  rangeBounds,
  rangeGroupItems,
  type RangeRule,
} from "./pivot-group-items.js";
export {
  DEFAULT_MAX_CHANGE,
  DEFAULT_MAX_ITERATIONS,
  MAX_ITERATIONS,
  MAX_VALIDATION_FORMULA_LENGTH,
  validatePlainWorkbookSnapshot,
  validateWorkbookSnapshot,
} from "./document-protocol.js";
export {
  columnsThatFit,
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
  rowsThatFit,
} from "./snapshot-limits.js";
export { borrowEngine } from "./engine.js";
export { errorMessage } from "./error-text.js";
export { isSheetwriteError, SheetwriteError } from "./errors.js";
export { MAX_EXTERNAL_SHEET_AREA } from "./external-link.js";
export {
  isSafeExternalHyperlink,
  MAX_HYPERLINK_DISPLAY_LENGTH,
  MAX_HYPERLINKS_PER_SHEET,
} from "./hyperlink.js";
export { sheetNameKey } from "./name-key.js";
export { formatNumber, numberFormatDateKind } from "./number-texts.js";
export {
  PIVOT_CALCULATED_FIELD_BASE,
  PIVOT_GROUP_FIELD_BASE,
  pivotValueCaption,
  pivotValueNumberFormat,
} from "./pivot-calculations.js";
export {
  MAX_ALT_TEXT,
  MAX_PICTURES_PER_SHEET,
  MAX_WORKBOOK_MEDIA,
  MAX_WORKBOOK_MEDIA_BYTES,
  mediaByteLength,
  sanitizePicture,
} from "./picture.js";
export { readImageHeader } from "./picture-bytes.js";
export { mediaId } from "./picture-digest.js";
export { validateSheetName } from "./sheet-name.js";
export {
  type BuiltSnapshotCheck,
  checkBuiltWorkbookSnapshot,
  type CheckedSnapshot,
  claimStoreBuiltSnapshot,
} from "./snapshot-check.js";
export { columnsLookAlike, formatCode, shownFormat, shownNumberFormat } from "./cell-look.js";
export { windowFormats } from "./data-window-reads.js";
export { isDynamicDateFilter } from "./store/autofilter.js";
export { MAX_VALIDATION_RULES } from "./store/ranges.js";
export { sortScalars } from "./text-order.js";
export {
  DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS,
  validateWorkbookTableName,
  validWorkbookTableXmlElement,
  workbookTableNameKey,
} from "./workbook-table.js";
export { withXlsxFormulaEngine } from "./xlsx-formulas.js";
export {
  type SnapshotCells,
  XlsxCells,
  type XlsxProblem,
  type XlsxRowRun,
  type XlsxValue,
} from "./xlsx-cells.js";
export { PageTurns } from "./page-turns.js";
export {
  type SpellFormula,
  type XlsxCellToWrite,
  XlsxFile,
  xlsxFileExcess,
  type XlsxFileLimits,
  type XlsxPart,
  type XlsxWrittenPart,
  type XlsxRelationship,
  type XlsxSheetParts,
  type XlsxWorkbookParts,
} from "./xlsx-file.js";
export { cellsOfSnapshot } from "./xlsx-snapshot-cells.js";
export type {
  ExcelModelPlan,
  ExcelModelQuery,
  ExcelModelSummary,
  NewExcelModel,
} from "./new-excel-model.js";
export { XlsxStoreCells } from "./xlsx-store-cells.js";
export { isDamagedModel, OpenExcelModel } from "./open-excel-model.js";
export type { SlopModelTable } from "./store/data-model.slop.js";
export { isDevelopmentBuild } from "./development-build.js";
export { DEFAULT_XLSX_RESOURCE_LIMITS, XlsxResourceError } from "./xlsx-resource-limits.js";
