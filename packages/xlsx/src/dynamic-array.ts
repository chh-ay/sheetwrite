// Excel's dynamic-array marking ([MS-XLSX] 2.4.87 dynamicArrayProperties).
// A formula cell's `cm` attribute names a cell metadata block of
// `xl/metadata.xml`; a block whose XLDAPR record sets `fDynamic` makes the
// formula a dynamic array, which spills. Without it, Excel reads the formula
// as a legacy one and adds implicit intersection, showing `=@SEQUENCE(3)` and
// one value. The same part holds the value metadata of rich error values
// (`rich-errors.ts`), which a cell's `vm` attribute names.

import { MAIN_NS, RELATIONSHIPS_NS } from "./format.js";
import {
  RICH_DATA_NS,
  RICH_VALUE_EXTENSION,
  RICH_VALUE_METADATA_TYPE,
  RICH_VALUE_TYPE,
} from "./rich-errors.js";
import { type XmlElement, xmlAttribute, xmlBoolean, xmlChild, xmlChildren } from "./xml.js";

export const SHEET_METADATA_REL = `${RELATIONSHIPS_NS}/sheetMetadata`;
export const SHEET_METADATA_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";
const DYNAMIC_ARRAY_NS = "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray";
const DYNAMIC_ARRAY_EXTENSION = "{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}";
const DYNAMIC_ARRAY_TYPE = "XLDAPR";

/** The `cm` value of the one cell metadata block that `sheetMetadataXml` writes. */
export const DYNAMIC_ARRAY_CELL_METADATA = "1";

/**
 * `xl/metadata.xml` as Excel 365 writes it: the XLDAPR type and its one cell
 * metadata block when `dynamicArrays` is set, then the XLRICHVALUE type with
 * one value metadata block for each of `richValues` rich values.
 */
export function sheetMetadataXml(dynamicArrays: boolean, richValues: number): string {
  const types: string[] = [];
  let body = "";
  if (dynamicArrays) {
    types.push(
      `<metadataType name="${DYNAMIC_ARRAY_TYPE}" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/>`,
    );
    body += `<futureMetadata name="${DYNAMIC_ARRAY_TYPE}" count="1"><bk><extLst><ext uri="${DYNAMIC_ARRAY_EXTENSION}"><xda:dynamicArrayProperties fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata>`;
  }
  let value_metadata = "";
  if (richValues > 0) {
    types.push(RICH_VALUE_METADATA_TYPE);
    const type = types.length;
    const future: string[] = [];
    const blocks: string[] = [];
    for (let index = 0; index < richValues; index++) {
      future.push(
        `<bk><extLst><ext uri="${RICH_VALUE_EXTENSION}"><xlrd:rvb i="${index}"/></ext></extLst></bk>`,
      );
      blocks.push(`<bk><rc t="${type}" v="${index}"/></bk>`);
    }
    body += `<futureMetadata name="${RICH_VALUE_TYPE}" count="${richValues}">${future.join("")}</futureMetadata>`;
    value_metadata = `<valueMetadata count="${richValues}">${blocks.join("")}</valueMetadata>`;
  }
  if (dynamicArrays) body += '<cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata>';
  const namespaces =
    (richValues > 0 ? ` xmlns:xlrd="${RICH_DATA_NS}"` : "") +
    (dynamicArrays ? ` xmlns:xda="${DYNAMIC_ARRAY_NS}"` : "");
  return (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n' +
    `<metadata xmlns="${MAIN_NS}"${namespaces}><metadataTypes count="${types.length}">${types.join("")}</metadataTypes>` +
    `${body}${value_metadata}</metadata>`
  );
}

/** Whether a future metadata block holds dynamic-array properties with `fDynamic` set. */
function is_dynamic_block(block: XmlElement): boolean {
  const extensions = xmlChild(block, "extLst");
  return (extensions ? xmlChildren(extensions, "ext") : []).some((extension) => {
    if (xmlAttribute(extension, "uri") !== DYNAMIC_ARRAY_EXTENSION) return false;
    const properties = xmlChild(extension, "dynamicArrayProperties");
    return properties !== undefined && xmlBoolean(xmlAttribute(properties, "fDynamic"));
  });
}

/**
 * The `cm` values that mark a formula cell as a dynamic array in the metadata
 * part `root`: each is the 1-based number of a cell metadata block with a
 * record of the XLDAPR type whose future metadata block sets `fDynamic`.
 */
export function dynamicArrayCellMetadata(root: XmlElement): ReadonlySet<string> {
  const types = xmlChild(root, "metadataTypes");
  const type_names = (types ? xmlChildren(types, "metadataType") : []).map((type) =>
    xmlAttribute(type, "name"),
  );
  const future = xmlChildren(root, "futureMetadata").find(
    (element) => xmlAttribute(element, "name") === DYNAMIC_ARRAY_TYPE,
  );
  const dynamic_blocks = (future ? xmlChildren(future, "bk") : []).map(is_dynamic_block);
  const cell_metadata = xmlChild(root, "cellMetadata");
  const marked = new Set<string>();
  for (const [index, block] of (cell_metadata ? xmlChildren(cell_metadata, "bk") : []).entries()) {
    const dynamic = xmlChildren(block, "rc").some(
      (record) =>
        type_names[Number(xmlAttribute(record, "t")) - 1] === DYNAMIC_ARRAY_TYPE &&
        dynamic_blocks[Number(xmlAttribute(record, "v"))] === true,
    );
    if (dynamic) marked.add(String(index + 1));
  }
  return marked;
}
