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
const RICH_VALUE_CONTENT = "application/vnd.ms-excel.rdrichvalue+xml";
const RICH_VALUE_STRUCTURE_CONTENT = "application/vnd.ms-excel.rdrichvaluestructure+xml";
const RICH_VALUE_TYPES_CONTENT = "application/vnd.ms-excel.rdrichvaluetypes+xml";
/** The rich data namespace, which `xl/metadata.xml` binds as `xlrd`. */
export const RICH_DATA_NS = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
const RICH_DATA_2_NS = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata2";
const ERROR_STRUCTURE = "_error";
/** The metadata type whose value metadata blocks name rich values. */
export const RICH_VALUE_TYPE = "XLRICHVALUE";
/** The extension of a future metadata block that names a rich value. */
export const RICH_VALUE_EXTENSION = "{3e2802c4-a4d2-4d8b-9148-e3be6c30e623}";
/** The XLRICHVALUE `metadataType` element, as Excel 365 writes it. */
export const RICH_VALUE_METADATA_TYPE = `<metadataType name="${RICH_VALUE_TYPE}" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1"/>`;
/** The error a rich error cell carries in `<v>`, for readers without rich data. */
export const RICH_ERROR_CACHED = "#VALUE!";

/** The `errorType` of each error that Excel writes as a rich value. */
const ERROR_TYPES = { "#SPILL!": 8, "#CALC!": 13 } as const;

/** An error that Excel writes as a rich value. */
export type RichErrorCode = keyof typeof ERROR_TYPES;

/** Whether Excel writes `error` as a rich value. */
export function isRichErrorCode(error: string): error is RichErrorCode {
  return Object.hasOwn(ERROR_TYPES, error);
}

/** Why a formula shows `#SPILL!`: Excel's sub-types of the error. */
export const SPILL_SUB_TYPES = {
  /** Cells in the spill range hold something. */
  blocked: 1,
  /** The spill range runs past the sheet's edge; Excel then writes no size. */
  pastEdge: 3,
  /** The formula or its spill range is in a table. */
  table: 5,
  /** The spill range covers merged cells. */
  merged: 6,
} as const;

/** One cell's rich error value, by how its error came about. */
export type RichError =
  /** A typed error value, or one a formula passes through an array. */
  | { readonly kind: "constant"; readonly error: RichErrorCode }
  /** A formula's error that came from another cell. */
  | { readonly kind: "propagated"; readonly error: RichErrorCode }
  /** A formula's own `#CALC!`, with Excel's sub-type for why. */
  | { readonly kind: "calc"; readonly subType: number }
  /**
   * A formula's blocked spill, with Excel's sub-type for why and the last row
   * and column offsets of the range it would cover.
   */
  | {
      readonly kind: "spill";
      readonly subType: number;
      readonly rowOffset: number;
      readonly colOffset: number;
    };

/** The keys of a structure, sorted by name as Excel writes them, and their values. */
function structure_of(error: RichError): { keys: string; values: readonly number[] } {
  switch (error.kind) {
    case "constant":
      return {
        keys: '<k n="errorType" t="i"/><k n="subType" t="i"/>',
        values: [ERROR_TYPES[error.error], 0],
      };
    case "propagated":
      return {
        keys: '<k n="errorType" t="i"/><k n="propagated" t="b"/>',
        values: [ERROR_TYPES[error.error], 1],
      };
    case "calc":
      return {
        keys: '<k n="errorType" t="i"/><k n="subType" t="i"/>',
        values: [ERROR_TYPES["#CALC!"], error.subType],
      };
    case "spill":
      return {
        keys: '<k n="colOffset" t="i"/><k n="errorType" t="i"/><k n="rwOffset" t="i"/><k n="subType" t="i"/>',
        values: [error.colOffset, ERROR_TYPES["#SPILL!"], error.rowOffset, error.subType],
      };
  }
}

/** Excel's `rdRichValueTypes.xml`, the same in every workbook it writes. */
const RICH_VALUE_TYPES_XML =
  '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n' +
  `<rvTypesInfo xmlns="${RICH_DATA_2_NS}" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><global><keyFlags>` +
  '<key name="_Self"><flag name="ExcludeFromFile" value="1"/><flag name="ExcludeFromCalcComparison" value="1"/></key>' +
  [
    "_DisplayString",
    "_Flags",
    "_Format",
    "_SubLabel",
    "_Attribution",
    "_Icon",
    "_Display",
    "_CanonicalPropertyNames",
    "_ClassificationId",
  ]
    .map((key) => `<key name="${key}"><flag name="ExcludeFromCalcComparison" value="1"/></key>`)
    .join("") +
  "</keyFlags></global></rvTypesInfo>";

/** A part of the workbook's rich data, with its content type and relationship. */
export interface RichDataPart {
  readonly name: string;
  readonly xml: string;
  readonly contentType: string;
  readonly relationship: string;
  /** The target from `xl/workbook.xml`. */
  readonly target: string;
}

/**
 * The rich error values of one export, collected as cells are written. Each
 * distinct value is written once, in the order cells first use it, as Excel
 * does.
 */
export class RichErrorValues {
  readonly #structures = new Map<string, number>();
  readonly #values = new Map<string, number>();

  /** Rich values written so far. */
  get size(): number {
    return this.#values.size;
  }

  /** The `vm` attribute of a cell holding `error`: its value metadata block, from 1. */
  valueMetadata(error: RichError): number {
    const { keys, values } = structure_of(error);
    let structure = this.#structures.get(keys);
    if (structure === undefined) {
      structure = this.#structures.size;
      this.#structures.set(keys, structure);
    }
    const value = `<rv s="${structure}">${values.map((part) => `<v>${part}</v>`).join("")}</rv>`;
    let index = this.#values.get(value);
    if (index === undefined) {
      index = this.#values.size;
      this.#values.set(value, index);
    }
    return index + 1;
  }

  /** The three rich data parts, once every cell is written; none without a value. */
  parts(): readonly RichDataPart[] {
    if (this.#values.size === 0) return [];
    const header = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
    const structures = [...this.#structures.keys()]
      .map((keys) => `<s t="${ERROR_STRUCTURE}">${keys}</s>`)
      .join("");
    return [
      {
        name: "xl/richData/rdrichvalue.xml",
        xml: `${header}<rvData xmlns="${RICH_DATA_NS}" count="${this.#values.size}">${[...this.#values.keys()].join("")}</rvData>`,
        contentType: RICH_VALUE_CONTENT,
        relationship: RICH_VALUE_REL,
        target: "richData/rdrichvalue.xml",
      },
      {
        name: "xl/richData/rdrichvaluestructure.xml",
        xml: `${header}<rvStructures xmlns="${RICH_DATA_NS}" count="${this.#structures.size}">${structures}</rvStructures>`,
        contentType: RICH_VALUE_STRUCTURE_CONTENT,
        relationship: RICH_VALUE_STRUCTURE_REL,
        target: "richData/rdrichvaluestructure.xml",
      },
      {
        name: "xl/richData/rdRichValueTypes.xml",
        xml: RICH_VALUE_TYPES_XML,
        contentType: RICH_VALUE_TYPES_CONTENT,
        relationship: RICH_VALUE_TYPES_REL,
        target: "richData/rdRichValueTypes.xml",
      },
    ];
  }
}

/** The error code of each `errorType` that Sheetwrite reads. */
const ERROR_CODES = new Map<number, RichErrorCode>([
  [ERROR_TYPES["#SPILL!"], "#SPILL!"],
  [ERROR_TYPES["#CALC!"], "#CALC!"],
]);

/**
 * The rich value that each value metadata block of the metadata part `root`
 * names, by block (a cell's `vm` less 1); undefined for a block that names
 * none.
 */
export function richValueMetadata(root: XmlElement): readonly (number | undefined)[] {
  const types = xmlChild(root, "metadataTypes");
  const type_names = (types ? xmlChildren(types, "metadataType") : []).map((type) =>
    xmlAttribute(type, "name"),
  );
  const future = xmlChildren(root, "futureMetadata").find(
    (element) => xmlAttribute(element, "name") === RICH_VALUE_TYPE,
  );
  const rich_values = (future ? xmlChildren(future, "bk") : []).map((block) => {
    const extensions = xmlChild(block, "extLst");
    const extension = (extensions ? xmlChildren(extensions, "ext") : []).find(
      (candidate) => xmlAttribute(candidate, "uri") === RICH_VALUE_EXTENSION,
    );
    const reference = extension ? xmlChild(extension, "rvb") : undefined;
    const index = Number(reference ? xmlAttribute(reference, "i") : undefined);
    return Number.isInteger(index) ? index : undefined;
  });
  const value_metadata = xmlChild(root, "valueMetadata");
  return (value_metadata ? xmlChildren(value_metadata, "bk") : []).map((block) => {
    const record = xmlChildren(block, "rc").find(
      (candidate) => type_names[Number(xmlAttribute(candidate, "t")) - 1] === RICH_VALUE_TYPE,
    );
    return record ? rich_values[Number(xmlAttribute(record, "v"))] : undefined;
  });
}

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
