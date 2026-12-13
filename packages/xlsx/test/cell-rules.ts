/**
 * The rules Excel enforces on the cell records of worksheet parts when it opens a package: a
 * worksheet that breaks one loses the cells in repair ("Removed Records: Cell information from
 * /xl/worksheets/sheetN.xml part"). Each problem names the part, the cell and the rule. Not a
 * schema check: the rules Excel is known to repair.
 */

import { cellA1 } from "@sheetwrite/core/codec";

import { parseCellReference } from "../src/cell-reference.js";
import { createCodecContext } from "../src/resources.js";
import { type SheetCell, sheetRowFromElement } from "../src/sheet-rows.js";
import { parseXml, type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "../src/xml.js";

const CONTEXT = createCodecContext("import");
const CONTENT_TYPE_PREFIX = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
const WORKSHEET_CONTENT = `${CONTENT_TYPE_PREFIX}worksheet+xml`;
const STYLES_CONTENT = `${CONTENT_TYPE_PREFIX}styles+xml`;
const SHARED_STRINGS_CONTENT = `${CONTENT_TYPE_PREFIX}sharedStrings+xml`;
/** The decimal and exponent forms of xsd:double; Excel refuses its INF and NaN. */
const NUMBER = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/u;
const INDEX = /^\d+$/u;
/**
 * The errors an error cell may hold. Excel repairs a file whose cell holds a newer error such as
 * `#SPILL!` as itself; it writes those as `#VALUE!` with a rich value (`metadata-rules.ts`).
 */
const CELL_ERRORS = new Set(["#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A"]);

type Files = Readonly<Record<string, Uint8Array>>;

function part_xml(files: Files, name: string | undefined): XmlElement | undefined {
  const bytes = name === undefined ? undefined : files[name];
  return name !== undefined && bytes ? parseXml(bytes, name, CONTEXT) : undefined;
}

/** The parts `[Content_Types].xml` gives each content type, by content type. */
export function partsByContentType(files: Files): Map<string, string[]> {
  const parts = new Map<string, string[]>();
  const root = part_xml(files, "[Content_Types].xml");
  for (const override of root ? xmlChildren(root, "Override") : []) {
    const type = xmlAttribute(override, "ContentType") ?? "";
    const named = parts.get(type) ?? [];
    named.push((xmlAttribute(override, "PartName") ?? "").replace(/^\//u, ""));
    parts.set(type, named);
  }
  return parts;
}

/** What a cell's `s` and shared string index point into. */
interface CellTargets {
  /** The `xf` records of `cellXfs`, which `s` indexes (MS-OI29500 §2.1.590 g). */
  readonly cellFormats: number;
  /** The `si` items of the shared string table, which a `t="s"` value indexes. */
  readonly sharedStrings: number;
}

/** The rules of one cell, at `name` in `part`. */
function cell_issues(part: string, name: string, cell: SheetCell, targets: CellTargets): string[] {
  const issues: string[] = [];
  if (cell.s !== undefined && !(INDEX.test(cell.s) && Number(cell.s) < targets.cellFormats)) {
    issues.push(
      `${part}: cell ${name} has style ${cell.s}, past the ${targets.cellFormats} cellXfs`,
    );
  }
  if (cell.t === "s" && !(INDEX.test(cell.value) && Number(cell.value) < targets.sharedStrings)) {
    issues.push(
      `${part}: cell ${name} has shared string ${cell.value}, past the ${targets.sharedStrings} strings`,
    );
  }
  if ((cell.t === undefined || cell.t === "n") && cell.value !== "" && !NUMBER.test(cell.value)) {
    issues.push(`${part}: number cell ${name} holds ${cell.value}`);
  }
  if (cell.t === "e" && !CELL_ERRORS.has(cell.value)) {
    issues.push(`${part}: error cell ${name} holds ${cell.value}`);
  }
  return issues;
}

/**
 * The rules of one worksheet's rows and cells: rows in ascending order, each cell in its row,
 * and a row's cells in ascending column order with no column twice. A row or cell without `r`
 * follows the one before it (MS-OI29500 §2.1.590 c).
 */
function worksheet_issues(part: string, root: XmlElement, targets: CellTargets): string[] {
  const issues: string[] = [];
  const sheet_data = xmlChild(root, "sheetData");
  let previous_row = -1;
  for (const element of sheet_data ? xmlChildren(sheet_data, "row") : []) {
    const row = sheetRowFromElement(element);
    const row_index = row.r === undefined ? previous_row + 1 : Number(row.r) - 1;
    if (!(row_index > previous_row)) {
      issues.push(`${part}: row ${row.r} repeats or is out of order`);
    }
    previous_row = row_index;

    let previous_col = -1;
    for (const cell of row.cells) {
      const name = cell.r ?? cellA1(row_index, previous_col + 1);
      const address = parseCellReference(name);
      if (address?.row !== row_index) {
        issues.push(`${part}: cell ${name} is not in row ${row_index + 1}`);
        continue;
      }
      if (address.col <= previous_col) {
        issues.push(`${part}: cell ${name} repeats or is out of column order`);
      }
      previous_col = address.col;
      issues.push(...cell_issues(part, name, cell, targets));
    }
  }
  return issues;
}

/** The problems Excel would repair in the cell records of every worksheet of unzipped `files`. */
export function cellRecordProblems(files: Files): string[] {
  const parts = partsByContentType(files);
  const styles = part_xml(files, parts.get(STYLES_CONTENT)?.[0]);
  const cell_formats = styles ? xmlChild(styles, "cellXfs") : undefined;
  const shared_strings = part_xml(files, parts.get(SHARED_STRINGS_CONTENT)?.[0]);
  const targets: CellTargets = {
    cellFormats: cell_formats ? xmlChildren(cell_formats, "xf").length : 0,
    sharedStrings: shared_strings ? xmlChildren(shared_strings, "si").length : 0,
  };

  const issues: string[] = [];
  for (const part of parts.get(WORKSHEET_CONTENT) ?? []) {
    const root = part_xml(files, part);
    if (root) issues.push(...worksheet_issues(part, root, targets));
  }
  return issues;
}
