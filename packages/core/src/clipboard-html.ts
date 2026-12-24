// The HTML of a copy: the table that the grid writes for other apps, and what it reads from
// theirs. Spreadsheets put formulas and Excel's Text format into it.

import { assertPasteBytes, countPasteRow } from "./clipboard-text.js";
import type { ClipboardSnapshot } from "./clipboard.js";
import { solidHexColor } from "./color-contrast.js";
import { cssFontFamily, firstFontFamily } from "./css-font-family.js";
import type { CellWrite } from "./pasted-cells.js";
import type { CellValue } from "./types/cell.js";
import type { PaintedAlign, PaintedStyle, PaintedVerticalAlign } from "./types/painted-style.js";
import type { Alignment, FontStyle, NumberFormat, Style } from "./types/style.js";

/**
 * The CSS a copied cell's alignment is written as: Fill, Center Across
 * Selection and Distributed have no CSS of their own, so they go as the
 * nearest alignment CSS has.
 */
const CSS_TEXT_ALIGN: Readonly<Record<PaintedAlign, string>> = {
  left: "left",
  center: "center",
  right: "right",
  fill: "left",
  justify: "justify",
  centerAcrossSelection: "center",
  distributed: "justify",
};

const CSS_VERTICAL_ALIGN: Readonly<Record<PaintedVerticalAlign, string>> = {
  top: "top",
  middle: "middle",
  bottom: "bottom",
  justify: "top",
  distributed: "middle",
};

/** Excel's Text format. */
const TEXT: NumberFormat = { code: "@" };

/**
 * The attribute on the HTML table of a copy or cut that holds its token.
 * Firefox and Safari keep only plain text and HTML on the clipboard, so a
 * grid finds its own copy or cut by this marker there.
 */
const CLIPBOARD_TOKEN_ATTRIBUTE = "data-sheetwrite-clipboard";
const CLIPBOARD_TOKEN_PATTERN = new RegExp(
  `\\b${CLIPBOARD_TOKEN_ATTRIBUTE}="([0-9a-f]{16,256})"`,
  "u",
);
/**
 * How much of the HTML holds the token: the table comes first, after the
 * wrapper a browser may add, so a large paste is not scanned.
 */
const CLIPBOARD_TOKEN_PREFIX = 1_024;

/** The token an HTML copy from a grid carries, or `null` for HTML from elsewhere. */
export function clipboardToken(html: string): string | null {
  return CLIPBOARD_TOKEN_PATTERN.exec(html.slice(0, CLIPBOARD_TOKEN_PREFIX))?.[1] ?? null;
}

function escape_html(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/** `snapshot` as a table that carries `token`. `look_of` gives what a format looks like. */
export function clipboardHtml(
  snapshot: ClipboardSnapshot,
  token: string,
  look_of: (format: Style) => PaintedStyle,
): string {
  let html = `<table ${CLIPBOARD_TOKEN_ATTRIBUTE}="${token}"><tbody>`;
  for (const row of snapshot.cells) {
    html += "<tr>";
    for (const cell of row) {
      const style = look_of(cell.style);
      const css: string[] = [];
      if (style.bold) css.push("font-weight:bold");
      if (style.italic) css.push("font-style:italic");
      const decoration = [
        ...(style.underline ? ["underline"] : []),
        ...(style.strikethrough ? ["line-through"] : []),
      ];
      if (decoration.length > 0) css.push(`text-decoration:${decoration.join(" ")}`);

      const color = style.color ? solidHexColor(style.color) : undefined;
      const background_color = style.backgroundColor
        ? solidHexColor(style.backgroundColor)
        : undefined;
      if (color) css.push(`color:${color}`);
      if (background_color) css.push(`background-color:${background_color}`);
      if (style.align) css.push(`text-align:${CSS_TEXT_ALIGN[style.align]}`);
      css.push(`vertical-align:${CSS_VERTICAL_ALIGN[style.verticalAlign]}`);
      if (style.fontFamily) css.push(`font-family:${cssFontFamily(style.fontFamily)}`);

      const style_attr = css.length > 0 ? ` style="${escape_html(css.join(";"))}"` : "";
      const text =
        cell.resolved === null
          ? ""
          : typeof cell.resolved === "boolean"
            ? cell.resolved
              ? "TRUE"
              : "FALSE"
            : String(cell.resolved);
      html += `<td${style_attr}>${escape_html(text)}</td>`;
    }

    html += "</tr>";
  }

  return `${html}</tbody></table>`;
}

function external_formula_source(source: string | null): string | null {
  if (!source?.startsWith("=")) return null;
  for (const char of source) {
    if (char.charCodeAt(0) <= 0x1f) return null;
  }
  return source;
}

function spreadsheet_formula(cell: Element): string | null {
  const direct =
    cell.getAttribute("data-sheetwrite-formula") ??
    cell.getAttribute("data-formula") ??
    cell.getAttribute("x:fmla");
  const safe_direct = external_formula_source(direct);
  if (safe_direct) return safe_direct;
  const sheets = cell.getAttribute("data-sheets-formula");
  if (!sheets) return null;
  try {
    const parsed = JSON.parse(sheets) as unknown;
    const source =
      typeof parsed === "string"
        ? parsed
        : parsed && typeof parsed === "object"
          ? Object.values(parsed as Record<string, unknown>).find(
              (value): value is string => typeof value === "string" && value.startsWith("="),
            )
          : null;
    return external_formula_source(source ?? null);
  } catch {
    return null;
  }
}

const HTML_VERTICAL: Readonly<Record<string, "top" | "center" | "bottom">> = {
  top: "top",
  middle: "center",
  bottom: "bottom",
};

/** Longest font name that a cell can have. */
const FONT_NAME_MAX = 31;

function style_from_html({ style: css }: HTMLElement): Style | undefined {
  const decoration = css.textDecoration.toLowerCase();
  const font: FontStyle = {};
  if (css.fontWeight === "bold" || Number(css.fontWeight) >= 600) font.bold = true;
  if (css.fontStyle === "italic") font.italic = true;
  if (decoration.includes("underline")) font.underline = "single";
  if (decoration.includes("line-through")) font.strikethrough = true;
  const color = solidHexColor(css.color);
  if (color !== undefined) font.color = color;
  const name = firstFontFamily(css.fontFamily);
  if (name !== "" && name.length <= FONT_NAME_MAX) font.name = name;

  const alignment: Alignment = {};
  const align = css.textAlign;
  if (align === "left" || align === "center" || align === "right" || align === "justify") {
    alignment.horizontal = align;
  }
  const vertical = HTML_VERTICAL[css.verticalAlign];
  if (vertical !== undefined) alignment.vertical = vertical;
  if (css.whiteSpace.includes("pre-wrap")) alignment.wrapText = true;

  const style: Style = {};
  if (Object.keys(font).length > 0) style.font = font;
  if (Object.keys(alignment).length > 0) style.alignment = alignment;
  const fill = solidHexColor(css.backgroundColor);
  if (fill !== undefined) style.fill = { solid: fill };
  return Object.keys(style).length > 0 ? style : undefined;
}

/**
 * Excel's Text format, `@`, as Excel writes it in the HTML it copies:
 * `mso-number-format:"\@"` in a class of the page's style sheet or in the
 * cell's own style.
 */
const MSO_TEXT_FORMAT = /mso-number-format\s*:\s*(["']?)\\?@\1\s*(?:;|$)/i;

/** The classes the pasted page's style sheets give Excel's Text format. */
function text_format_classes(document: Document): Set<string> | null {
  let classes: Set<string> | null = null;
  for (const sheet of document.querySelectorAll("style")) {
    for (const rule of (sheet.textContent ?? "").matchAll(/([^{}]+)\{([^}]*)\}/g)) {
      if (!MSO_TEXT_FORMAT.test(rule[2] ?? "")) continue;
      for (const name of (rule[1] ?? "").matchAll(/\.([\w-]+)/g)) {
        (classes ??= new Set()).add(name[1] ?? "");
      }
    }
  }
  return classes;
}

/**
 * Whether Excel's HTML marks `cell` as text: its Text format, by class or
 * style, or `x:str`, which Excel writes on a cell whose value is a string.
 */
function excel_text_cell(cell: Element, classes: Set<string> | null): boolean {
  if (cell.hasAttribute("x:str")) return true;
  if (MSO_TEXT_FORMAT.test(cell.getAttribute("style") ?? "")) return true;
  if (classes !== null) {
    for (const name of cell.classList) if (classes.has(name)) return true;
  }
  return false;
}

/**
 * The table in pasted HTML, or null when it holds none.
 * @throws {@link PasteTooLargeError}
 */
export function parseClipboardHtml(html: string, values_only: boolean): CellWrite[][] | null {
  if (typeof DOMParser === "undefined") return null;
  assertPasteBytes(html);
  const document = new DOMParser().parseFromString(html, "text/html");
  const table = document.querySelector("table");
  if (!table) return null;
  const text_classes = text_format_classes(document);
  const grid: CellWrite[][] = [];
  let cell_count = 0;
  for (const row of table.querySelectorAll(
    ":scope > thead > tr, :scope > tbody > tr, :scope > tr",
  )) {
    const cells = row.querySelectorAll(":scope > th, :scope > td");
    if (cells.length === 0) continue;
    cell_count = countPasteRow(grid.length + 1, cells.length, cell_count);
    const values: CellWrite[] = [];
    for (const cell of cells) {
      const formula = values_only ? null : spreadsheet_formula(cell);
      const style =
        values_only || !(cell instanceof HTMLElement) ? undefined : style_from_html(cell);
      const value: CellValue = formula
        ? { kind: "formula", src: formula }
        : { kind: "literal", value: cell.textContent ?? "" };
      // As Excel's paste does, a text cell keeps its text, and its Text format
      // unless only values are pasted.
      values.push(
        !formula && excel_text_cell(cell, text_classes)
          ? { value, style: values_only ? style : { ...style, numberFormat: TEXT }, text: true }
          : { value, style },
      );
    }
    grid.push(values);
  }
  return grid.length > 0 ? grid : null;
}
