// The words the panels use for parts of a workbook. A panel that names a
// sheet setting, a workbook setting or a style property takes the word from
// these maps, never the property name: users read "frozen columns", not
// `frozenCols`. Each map is keyed by its type, so a new property does not
// compile until it has a word.

import type { Sheet, Workbook } from "../types/document.js";
import type { Alignment, FontStyle, Style } from "../types/style.js";

/** Sheet settings; `order` is the sheet's place among the tabs. */
export const SHEET_FIELD_WORDS: Readonly<Record<Exclude<keyof Sheet, "id"> | "order", string>> = {
  name: "name",
  kind: "sheet type",
  dashboard: "dashboard",
  visibility: "visibility",
  tabColor: "tab color",
  columns: "columns",
  rowCount: "number of rows",
  rowHeights: "row heights",
  hiddenRows: "hidden rows",
  rowGroups: "row groups",
  conditionalFormats: "conditional formatting",
  hyperlinks: "links",
  validationRules: "data validation",
  protectedRanges: "protected ranges",
  spillHolders: "spilled arrays",
  notes: "notes",
  sortKeys: "sort",
  sortState: "sort",
  filters: "filters",
  autoFilter: "filter buttons",
  merges: "merged cells",
  frozenRows: "frozen rows",
  frozenCols: "frozen columns",
  activeCell: "active cell",
  zoom: "zoom",
  rightToLeft: "right-to-left",
  split: "split",
  tables: "tables",
  charts: "charts",
  pivots: "PivotTables",
  slicers: "slicers and timelines",
  pictures: "pictures",
  order: "position",
};

/** Workbook settings; the sheets and the kept file parts are reported on their own. */
export const WORKBOOK_FIELD_WORDS: Readonly<
  Record<Exclude<keyof Workbook, "sheets" | "activeSheet" | "xlsxSource">, string>
> = {
  namedRanges: "defined names",
  calculation: "calculation options",
  plainStyle: "Normal style",
  defaultFont: "default font",
  themeColors: "theme colors",
  dataModel: "data model",
  queries: "queries",
  externalLinks: "links to other workbooks",
  media: "pictures' images",
};

/** Cell format properties: those of a font and an alignment by their own names. */
export const STYLE_FIELD_WORDS: Readonly<
  Record<
    Exclude<keyof Style, "font" | "alignment"> | keyof FontStyle | keyof Alignment,
    string
  >
> = {
  bold: "bold",
  italic: "italic",
  underline: "underline",
  strikethrough: "strikethrough",
  size: "font size",
  name: "font",
  family: "font",
  characterSet: "font",
  themeFont: "font",
  color: "font color",
  position: "superscript or subscript",
  outline: "font outline",
  shadow: "font shadow",
  condense: "font width",
  extend: "font width",
  fill: "fill",
  horizontal: "horizontal alignment",
  vertical: "vertical alignment",
  indent: "indent",
  relativeIndent: "indent",
  shrinkToFit: "shrink to fit",
  rotation: "text orientation",
  justifyLastLine: "horizontal alignment",
  readingOrder: "text direction",
  numberFormat: "number format",
  wrapText: "text wrapping",
  borders: "borders",
  protection: "cell protection",
};

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

/**
 * The words for `fields` as one English list, each word once: "frozen
 * columns, row groups, and sort". A field without a word, from a newer file,
 * reads as "other settings".
 */
export function fieldList(
  fields: readonly string[],
  words: Readonly<Record<string, string>>,
): string {
  const named = new Set<string>();
  for (const field of fields) {
    named.add((Object.hasOwn(words, field) ? words[field] : undefined) ?? "other settings");
  }

  return LIST.format(named);
}

/** `count` with the locale's grouping and the noun it counts: "1 row", "1,200 rows". */
export function countText(count: number, noun: string, plural = `${noun}s`): string {
  return `${count.toLocaleString()} ${count === 1 ? noun : plural}`;
}
