/**
 * Format contracts that the XLSX reader and writer share: OOXML namespaces,
 * the hidden metadata sheet, Excel's default font metrics and column width
 * units, and ISO dates.
 */

import type { WorkbookFont } from "@sheetwrite/core";
import { dateToSerial, serialToDate } from "@sheetwrite/core/codec";

/** SpreadsheetML, as written; `MAIN_NAMESPACES` also accepts Strict OOXML. */
export const MAIN_NS = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
export const MAIN_NAMESPACES = [MAIN_NS, "http://purl.oclc.org/ooxml/spreadsheetml/main"] as const;

/** DrawingML, as written; `DRAWINGML_NAMESPACES` also accepts Strict OOXML. */
export const DRAWINGML_NS = "http://schemas.openxmlformats.org/drawingml/2006/main";
export const DRAWINGML_NAMESPACES = [
  DRAWINGML_NS,
  "http://purl.oclc.org/ooxml/drawingml/main",
] as const;

/** Office document relationship types (`r:` attributes), as written and in Strict OOXML. */
export const RELATIONSHIPS_NS =
  "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
export const STRICT_RELATIONSHIPS_NS = "http://purl.oclc.org/ooxml/officeDocument/relationships";

/** OPC package parts: `.rels` parts and `[Content_Types].xml`. */
export const PACKAGE_RELATIONSHIPS_NS =
  "http://schemas.openxmlformats.org/package/2006/relationships";
export const CONTENT_TYPES_NS = "http://schemas.openxmlformats.org/package/2006/content-types";

/** Name prefix of the hidden sheet that holds Sheetwrite's workbook metadata. */
export const META_STEM = "__sheetwrite_meta__";
/** First cell of that sheet, which marks it as Sheetwrite's metadata. */
export const META_MARKER = "sheetwrite-workbook-metadata-v1";

/**
 * What Sheetwrite has written before the rows of its hidden sheet since 0.5. A program that opens
 * and saves the file writes it in its own way, so this tells whose file it is. Changing it makes
 * every older file look like one that another program has saved.
 */
export function metadataSheetHead(rows: number): string {
  return `<dimension ref="A1:A${rows}"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/>`;
}

/**
 * Excel's sheet print names: XLSX writes them with the `_xlnm.` prefix and a
 * `localSheetId`, and Name Manager lists them without it, scoped to the sheet.
 */
const SHEET_PRINT_NAMES = ["Print_Area", "Print_Titles"] as const;

/** Excel's spelling of `name` when it is a sheet print name, which Excel matches in any case. */
export function sheetPrintName(name: string): string | undefined {
  const key = name.toLowerCase();
  return SHEET_PRINT_NAMES.find((candidate) => candidate.toLowerCase() === key);
}

/** A sheet view's zoom at 100 %, and Excel's smallest and largest zoom, in percent. */
export const FULL_ZOOM_PERCENT = 100;
export const MIN_ZOOM_PERCENT = 10;
export const MAX_ZOOM_PERCENT = 400;

/** A split's position is in twentieths of a point, 15 to a CSS pixel at 96 DPI. */
export const TWIPS_PER_PIXEL = 15;

const PX_PER_POINT = 96 / 72;

/**
 * The default font of a workbook that has none: Excel 2007-2021's Calibri
 * 11. Excel 365 starts new workbooks in Aptos Narrow 11, but that is a cloud
 * font older Excel, LibreOffice and Google Sheets lack, while Calibri is
 * installed with every Office and has a metric-compatible substitute
 * (Carlito) elsewhere. Both draw digits 7 px wide, so widths match either way.
 */
export const FALLBACK_DEFAULT_FONT: WorkbookFont = {
  fontFamily: "Calibri",
  fontSize: 11 * PX_PER_POINT,
};

/** Excel's metrics of a workbook default font at 96 DPI. */
export interface DefaultFontMetrics {
  /** Maximum digit width in pixels: the unit of `CT_Col` widths. */
  readonly digitWidth: number;
  /** Height of a row of default-font text, in points (`defaultRowHeight`). */
  readonly rowHeight: number;
}

/** Excel's metrics of a family at one size, which other sizes scale from. */
interface MeasuredFont extends DefaultFontMetrics {
  readonly points: number;
}

const CALIBRI_11: MeasuredFont = { points: 11, digitWidth: 7, rowHeight: 15 };
const DENGXIAN_11: MeasuredFont = { points: 11, digitWidth: 8, rowHeight: 14.25 };
const SIMSUN_11: MeasuredFont = { points: 11, digitWidth: 8, rowHeight: 13.5 };

/**
 * What Excel shows for the default fonts of its own versions and locales, by
 * lower-case family name: column width 8.43 at 64 px and row height 15 for
 * Calibri 11 and Aptos Narrow 11, 8.43 at 64 px and 12.75 for Arial 10 (Excel
 * 97-2003), and 8.38 at 72 px for the Chinese 等线 11 and 宋体 11. A `Map`,
 * because document family names such as `constructor` must not reach
 * `Object.prototype`.
 */
const MEASURED_FONTS: ReadonlyMap<string, MeasuredFont> = new Map([
  ["calibri", CALIBRI_11],
  ["aptos narrow", CALIBRI_11],
  ["arial", { points: 10, digitWidth: 7, rowHeight: 12.75 }],
  ["dengxian", DENGXIAN_11],
  ["等线", DENGXIAN_11],
  ["simsun", SIMSUN_11],
  ["宋体", SIMSUN_11],
]);

/**
 * Excel's metrics of the workbook default font `font`: measured ones for
 * Excel's own default fonts, scaled in proportion for their other sizes, and
 * Calibri's scaled for any other family. Rows are a whole number of pixels.
 */
export function defaultFontMetrics(font: WorkbookFont): DefaultFontMetrics {
  const measured = MEASURED_FONTS.get(font.fontFamily.toLowerCase()) ?? CALIBRI_11;
  const scale = font.fontSize / PX_PER_POINT / measured.points;
  const row_pixels = Math.max(1, Math.round(measured.rowHeight * PX_PER_POINT * scale));
  return {
    digitWidth: Math.max(1, Math.round(measured.digitWidth * scale)),
    rowHeight: (row_pixels * 72) / 96,
  };
}

/** `CT_Col` widths are stored in 1/256ths of a character. */
const COLUMN_WIDTH_FRACTIONS = 256;

/**
 * Pixels of a `CT_Col` width in characters of `digitWidth` pixels. The width
 * already includes the five pixels of padding. ECMA-376's half-digit
 * rounding is truncated before characters convert to pixels.
 */
export function columnWidthPixels(width: number, digitWidth: number): number {
  return Math.max(
    1,
    Math.floor(
      ((COLUMN_WIDTH_FRACTIONS * width + Math.floor(COLUMN_WIDTH_FRACTIONS / 2 / digitWidth)) /
        COLUMN_WIDTH_FRACTIONS) *
        digitWidth,
    ),
  );
}

/** The `CT_Col` width in characters of `digitWidth` pixels, to 1/256th, of a column `pixels` wide. */
export function columnWidthCharacters(pixels: number, digitWidth: number): number {
  return Math.floor((pixels / digitWidth) * COLUMN_WIDTH_FRACTIONS) / COLUMN_WIDTH_FRACTIONS;
}

const TIME_ZONE_SUFFIX = /(?:Z|[+-]\d{2}:\d{2})$/i;
const DATE_TIME_PREFIX = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/;

/**
 * The 1900-system serial of an ISO 8601 date (`t="d"` cells, pivot `d`
 * items), or undefined when it is not one. A date-time without a zone is UTC,
 * like a date without a time.
 */
export function isoDateSerial(text: string): number | undefined {
  const unzoned_date_time = DATE_TIME_PREFIX.test(text) && !TIME_ZONE_SUFFIX.test(text);
  const date = new Date(unzoned_date_time ? `${text}Z` : text);
  return Number.isFinite(date.getTime()) ? dateToSerial(date) : undefined;
}

/** The `xsd:dateTime` of a 1900-system serial, as `rangePr` bounds and pivot `d` items hold it. */
export function serialIsoDate(serial: number): string {
  return serialToDate(serial).toISOString().slice(0, 19);
}
