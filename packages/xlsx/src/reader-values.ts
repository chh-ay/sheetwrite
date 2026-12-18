import type { CellValue, MergeRange } from "@sheetwrite/core";
import { CELL_ERROR_CODES } from "@sheetwrite/core/codec";

import { parseCellRect } from "./cell-reference.js";
import { isoDateSerial, MAIN_NAMESPACES } from "./format.js";
import { OpcPackage } from "./opc.js";
import { ModuleCellValue, type SavedCellValue } from "./reader-types.js";
import {
  assertResource,
  boundedErrorText,
  emitWarning,
  type XlsxCodecContext,
} from "./resources.js";
import type { SheetCell } from "./sheet-rows.js";
import { type ParsedCellStyle } from "./styles.js";
import {
  assertXmlRoot,
  decodeXstring,
  parseXml,
  type XmlElement,
  xmlChild,
  xmlChildren,
  xmlLocalName,
  xmlRootMatches,
} from "./xml.js";
import { normalizePartName } from "./zip.js";

export function readerFailure(message: string): never {
  throw new TypeError(boundedErrorText(`Sheetwrite: invalid XLSX workbook: ${message}`));
}

export function displayText(element: XmlElement): string {
  if (xmlLocalName(element.name) === "t") return decodeXstring(element.text);
  let text = "";
  for (const child of element.children) {
    const local_name = xmlLocalName(child.name);
    if (local_name === "t") text += decodeXstring(child.text);
    else if (local_name === "r") {
      for (const run_text of xmlChildren(child, "t")) text += decodeXstring(run_text.text);
    }
  }
  return text;
}

export function parseUnsigned(value: string | undefined, description: string): number {
  const text = value?.trim() ?? "";
  if (!/^\d+$/.test(text)) return readerFailure(`${description} is invalid`);
  const parsed = Number(text);
  if (!Number.isSafeInteger(parsed)) return readerFailure(`${description} is invalid`);
  return parsed;
}

export function parseRange(value: string): MergeRange {
  return parseCellRect(value) ?? readerFailure(`range ${value} is invalid`);
}

export function parseSharedStrings(
  packageFile: OpcPackage,
  part: string | undefined,
  context: XlsxCodecContext,
): string[] {
  if (!part) return [];
  const strings: string[] = [];
  let warned_rich_text = false;
  let warned_phonetic = false;
  const process_item = (item: XmlElement): void => {
    assertResource(context, "maxSharedStrings", strings.length + 1);
    const rich_runs = xmlChildren(item, "r");
    if (rich_runs.length > 0 && !warned_rich_text) {
      warned_rich_text = true;
      emitWarning(context, {
        code: "rich-text",
        message: "Rich text formatting was flattened",
        part,
      });
    }
    if (!warned_phonetic && (xmlChildren(item, "rPh").length > 0 || xmlChild(item, "phoneticPr"))) {
      warned_phonetic = true;
      emitWarning(context, {
        code: "rich-text",
        message: "Phonetic guide text was omitted from the displayed shared string",
        part,
      });
    }
    strings.push(displayText(item));
  };
  const name = normalizePartName(part);
  const root = parseXml(packageFile.read(name), name, context, {
    parent: "sst",
    parentIsRoot: true,
    shouldStream: (root_element) => xmlRootMatches(root_element, "sst", MAIN_NAMESPACES),
    // Only `si` children hold strings; other children are skipped.
    child: (item) => {
      if (xmlLocalName(item.name) === "si") process_item(item);
    },
  });
  assertXmlRoot(root, "sst", MAIN_NAMESPACES, part);
  return strings;
}

/**
 * A cell's kind as the module reader gives it: the value's type in the low
 * three bits, then flags. Mirrors `crates/xlsx-wasm/src/sheet.rs`.
 */
export const MODULE_VALUE_MASK = 7;
export const MODULE_VALUE_BLANK = 0;
export const MODULE_VALUE_NUMBER = 1;
export const MODULE_VALUE_BOOLEAN = 2;
export const MODULE_VALUE_SHARED_STRING = 3;
export const MODULE_VALUE_INLINE_STRING = 4;
export const MODULE_VALUE_TEXT = 5;
export const MODULE_VALUE_ERROR = 6;
export const MODULE_VALUE_DATE = 7;
export const MODULE_CELL_FORMULA = 8;
export const MODULE_CELL_RICH_TEXT = 16;
export const MODULE_CELL_PHONETIC_TEXT = 32;

/** What `literalFromModuleCell` reads a cell's value in. */
export interface ModuleLiteralScope {
  readonly sharedStrings: readonly string[];
  readonly context: XlsxCodecContext;
  readonly sheet: string;
  readonly date1904: boolean;
}

/** `literalFromCell` for a cell the module reader read: the same values and warnings. */
export function literalFromModuleCell(
  cell: Readonly<Pick<ModuleCellValue, "kind" | "number" | "text" | "valueMetadata">>,
  style: ParsedCellStyle,
  scope: ModuleLiteralScope,
  address: () => string,
): CellValue | null {
  const { context, sheet } = scope;
  switch (cell.kind & MODULE_VALUE_MASK) {
    case MODULE_VALUE_INLINE_STRING:
      if (cell.kind & MODULE_CELL_RICH_TEXT) {
        emitWarning(context, {
          code: "rich-text",
          message: "Inline rich text formatting was flattened",
          sheet,
          cell: address(),
        });
      }
      if (cell.kind & MODULE_CELL_PHONETIC_TEXT) {
        emitWarning(context, {
          code: "rich-text",
          message: "Phonetic guide text was omitted from the displayed inline string",
          sheet,
          cell: address(),
        });
      }
      return { kind: "literal", value: cell.text };
    case MODULE_VALUE_SHARED_STRING: {
      const value = scope.sharedStrings[cell.number];
      if (value === undefined)
        return readerFailure(`shared string index ${cell.number} at ${address()} is out of range`);
      return { kind: "literal", value };
    }
    case MODULE_VALUE_TEXT:
      return { kind: "literal", value: cell.text };
    case MODULE_VALUE_BOOLEAN:
      return { kind: "literal", value: cell.number === 1 };
    case MODULE_VALUE_DATE: {
      const serial =
        isoDateSerial(cell.text) ?? readerFailure(`date value at ${address()} is invalid`);
      return { kind: "literal", value: serial };
    }
    case MODULE_VALUE_ERROR:
      return error_literal(cell.text, cell.valueMetadata > 0 ? cell.valueMetadata : undefined, {
        context,
        sheet,
        address,
      });
    case MODULE_VALUE_NUMBER:
      return {
        kind: "literal",
        value: style.date && scope.date1904 ? cell.number + DATE_1904_OFFSET_DAYS : cell.number,
      };
    default:
      return style.style ? { kind: "literal", value: null } : null;
  }
}

/** Days from 1900-01-00 to 1904-01-01, which a 1904 workbook's serials leave out. */
const DATE_1904_OFFSET_DAYS = 1462;

/** An error cell's value: a rich error its `vm` names, else the saved error text. */
function error_literal(
  value_text: string,
  value_metadata: number | undefined,
  scope: { readonly context: XlsxCodecContext; readonly sheet: string; address(): string },
): CellValue {
  const { context, sheet } = scope;
  // Excel saves its newer errors as `#VALUE!` with `vm` naming a rich value
  // that holds the error; one Sheetwrite has no equivalent for keeps the
  // saved error.
  if (value_metadata !== undefined) {
    const rich_error = context.richErrorCodes?.[value_metadata - 1];
    if (rich_error !== undefined) return { kind: "error", error: rich_error };
    emitWarning(context, {
      code: "unsupported-cell-value",
      message: `Excel error without a Sheetwrite equivalent was read as its saved ${value_text}`,
      sheet,
      cell: scope.address(),
    });
  }
  // One of the error constants a user can type is an error value, as in Excel.
  const error = CELL_ERROR_CODES.find((code) => code === value_text);
  if (error !== undefined) return { kind: "error", error };
  emitWarning(context, {
    code: "unsupported-cell-value",
    message: "Unbound Excel error was preserved as text",
    sheet,
    cell: scope.address(),
  });
  return { kind: "literal", value: value_text };
}

/** The saved value of a formula cell, read by the reader that read it. */
export function literalFromSaved(
  saved: SavedCellValue,
  style: ParsedCellStyle,
  scope: ModuleLiteralScope,
  address: string,
): CellValue | null {
  return saved instanceof ModuleCellValue
    ? literalFromModuleCell(saved, style, scope, () => address)
    : literalFromCell(
        saved,
        scope.sharedStrings,
        style,
        scope.context,
        scope.sheet,
        address,
        scope.date1904,
      );
}

export function literalFromCell(
  cell: SheetCell,
  sharedStrings: readonly string[],
  style: ParsedCellStyle,
  context: XlsxCodecContext,
  sheet: string,
  address: string,
  date1904: boolean,
): CellValue | null {
  const value_text = cell.value;
  const type = cell.t;
  if (type === "inlineStr") {
    const inline = cell.inline;
    if (inline === undefined) return { kind: "literal", value: "" };
    if (xmlChild(inline, "r")) {
      emitWarning(context, {
        code: "rich-text",
        message: "Inline rich text formatting was flattened",
        sheet,
        cell: address,
      });
    }
    if (xmlChild(inline, "rPh") || xmlChild(inline, "phoneticPr")) {
      emitWarning(context, {
        code: "rich-text",
        message: "Phonetic guide text was omitted from the displayed inline string",
        sheet,
        cell: address,
      });
    }
    return { kind: "literal", value: displayText(inline) };
  }
  if (type === "s") {
    const index = parseUnsigned(value_text, `shared string index at ${address}`);
    const value = sharedStrings[index];
    if (value === undefined)
      return readerFailure(`shared string index ${index} at ${address} is out of range`);
    return { kind: "literal", value };
  }
  if (type === "str") return { kind: "literal", value: decodeXstring(value_text) };
  if (type === "b")
    return { kind: "literal", value: value_text === "1" || value_text.toLowerCase() === "true" };
  if (type === "d") {
    const serial =
      isoDateSerial(value_text) ?? readerFailure(`date value at ${address} is invalid`);
    return { kind: "literal", value: serial };
  }
  if (type === "e") {
    return error_literal(value_text, cell.vm === undefined ? undefined : Number(cell.vm), {
      context,
      sheet,
      address: () => address,
    });
  }
  if (value_text === "") return style.style ? { kind: "literal", value: null } : null;
  const number = Number(value_text);
  if (!Number.isFinite(number)) return readerFailure(`numeric value at ${address} is invalid`);
  return {
    kind: "literal",
    value: style.date && date1904 ? number + DATE_1904_OFFSET_DAYS : number,
  };
}
