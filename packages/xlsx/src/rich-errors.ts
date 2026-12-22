// Excel's newer error values in cells, `#SPILL!` and `#CALC!`, as Excel 365
// saves them (rich data, [MS-XLSX] 2.3.6). The cell is written `t="e"` with
// `#VALUE!`, the error that older readers know, and its `vm` attribute names a
// value metadata block of `xl/metadata.xml`. That block names a rich value of
// `xl/richData/rdrichvalue.xml`, whose `_error` structure gives the error type
// and, for a formula result, why the formula returned it. A cell written as
// `t="e"` with `#SPILL!` or `#CALC!` itself makes Excel repair the file.

import { type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "./xml.js";

const RICH_DATA_RELATIONSHIP_NS = "http://schemas.microsoft.com/office/2017/06/relationships";
export const RICH_VALUE_REL = `${RICH_DATA_RELATIONSHIP_NS}/rdRichValue`;
export const RICH_VALUE_STRUCTURE_REL = `${RICH_DATA_RELATIONSHIP_NS}/rdRichValueStructure`;
const RICH_VALUE_TYPES_REL = `${RICH_DATA_RELATIONSHIP_NS}/rdRichValueTypes`;
/** The workbook relationships of the three rich data parts. */
export const RICH_DATA_RELATIONSHIPS: readonly string[] = [
  RICH_VALUE_REL,
  RICH_VALUE_STRUCTURE_REL,
  RICH_VALUE_TYPES_REL,
];
const ERROR_STRUCTURE = "_error";
/** The `errorType` of each error that Excel writes as a rich value. */
const ERROR_TYPES = { "#SPILL!": 8, "#CALC!": 13 } as const;

/** An error that Excel writes as a rich value. */
export type RichErrorCode = keyof typeof ERROR_TYPES;

/** The error code of each `errorType` that Sheetwrite reads. */
const ERROR_CODES = new Map<number, RichErrorCode>([
  [ERROR_TYPES["#SPILL!"], "#SPILL!"],
  [ERROR_TYPES["#CALC!"], "#CALC!"],
]);

/**
 * The error each rich value of `values` holds, by index, read against the
 * structures of `structures`; undefined for a value that is not an `_error`
 * Sheetwrite has.
 */
export function richErrorCodes(
  values: XmlElement,
  structures: XmlElement | undefined,
): readonly (RichErrorCode | undefined)[] {
  const error_type_positions = (structures ? xmlChildren(structures, "s") : []).map((structure) =>
    xmlAttribute(structure, "t") === ERROR_STRUCTURE
      ? xmlChildren(structure, "k").findIndex((key) => xmlAttribute(key, "n") === "errorType")
      : -1,
  );
  return xmlChildren(values, "rv").map((value) => {
    const position = error_type_positions[Number(xmlAttribute(value, "s"))] ?? -1;
    if (position < 0) return undefined;
    const text = xmlChildren(value, "v")[position]?.text;
    return text === undefined ? undefined : ERROR_CODES.get(Number(text));
  });
}
