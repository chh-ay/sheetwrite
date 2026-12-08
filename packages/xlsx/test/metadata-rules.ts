/**
 * The rules Excel enforces on cell and value metadata when it opens a package: a cell's `cm`
 * names a cell metadata block of `xl/metadata.xml`, a cell's `vm` names a value metadata block
 * whose XLRICHVALUE record names a rich value of `xl/richData/rdrichvalue.xml`, and that value's
 * structure exists. Each problem names the part, the cell and the rule. Not a schema check: the
 * rules Excel is known to repair.
 */

import { sheetRowFromElement } from "../src/sheet-rows.js";
import { type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "../src/xml.js";
import { partsByContentType } from "./cell-rules.js";
import { type Files, partXml } from "./table-rules.js";

const WORKSHEET_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const METADATA_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";
const RICH_VALUE_CONTENT = "application/vnd.ms-excel.rdrichvalue+xml";
const RICH_VALUE_STRUCTURE_CONTENT = "application/vnd.ms-excel.rdrichvaluestructure+xml";

function part_xml(files: Files, name: string | undefined): XmlElement | undefined {
  return name === undefined ? undefined : partXml(files, name);
}

/** The children of `root`'s `name` element, and a problem when its `count` is not their number. */
function counted(
  part: string,
  root: XmlElement | undefined,
  name: string,
  child: string,
  issues: string[],
): readonly XmlElement[] {
  const element = root ? xmlChild(root, name) : undefined;
  const children = element ? xmlChildren(element, child) : [];
  const count = element ? xmlAttribute(element, "count") : undefined;
  if (count !== undefined && Number(count) !== children.length) {
    issues.push(`${part}: ${name} count ${count} is not its ${children.length} ${child}`);
  }
  return children;
}

/** For each value metadata block, the rich value its XLRICHVALUE record names, or a problem. */
function value_blocks(part: string, root: XmlElement, issues: string[]): (number | string)[] {
  const types = counted(part, root, "metadataTypes", "metadataType", issues).map((type) =>
    xmlAttribute(type, "name"),
  );
  const future = xmlChildren(root, "futureMetadata").find(
    (element) => xmlAttribute(element, "name") === "XLRICHVALUE",
  );
  const futures = future ? xmlChildren(future, "bk") : [];
  return counted(part, root, "valueMetadata", "bk", issues).map((block, index) => {
    const record = xmlChild(block, "rc");
    const type = types[Number(record ? xmlAttribute(record, "t") : 0) - 1];
    if (type !== "XLRICHVALUE") return `value metadata block ${index + 1} is not XLRICHVALUE`;
    const future_block = futures[Number(record ? xmlAttribute(record, "v") : -1)];
    const extension = future_block
      ? xmlChild(xmlChild(future_block, "extLst") ?? future_block, "ext")
      : undefined;
    const reference = extension ? xmlChild(extension, "rvb") : undefined;
    const rich_value = Number(reference ? xmlAttribute(reference, "i") : undefined);
    return Number.isInteger(rich_value)
      ? rich_value
      : `value metadata block ${index + 1} names no XLRICHVALUE future block`;
  });
}

/** The problems of every rich value: each names a structure that exists, with one value per key. */
function rich_value_issues(
  files: Files,
  parts: Map<string, string[]>,
): {
  issues: string[];
  values: number;
} {
  const issues: string[] = [];
  const values_part = parts.get(RICH_VALUE_CONTENT)?.[0];
  const structures_part = parts.get(RICH_VALUE_STRUCTURE_CONTENT)?.[0] ?? "";
  const values = part_xml(files, values_part);
  const structures = part_xml(files, structures_part);
  if (!values || values_part === undefined) return { issues, values: 0 };
  const keys = (structures ? xmlChildren(structures, "s") : []).map(
    (structure) => xmlChildren(structure, "k").length,
  );
  const count = xmlAttribute(values, "count");
  const rich_values = xmlChildren(values, "rv");
  if (count !== undefined && Number(count) !== rich_values.length) {
    issues.push(`${values_part}: count ${count} is not its ${rich_values.length} values`);
  }
  for (const [index, value] of rich_values.entries()) {
    const structure = keys[Number(xmlAttribute(value, "s"))];
    if (structure === undefined) {
      issues.push(`${values_part}: value ${index} names a missing structure`);
    } else if (xmlChildren(value, "v").length !== structure) {
      issues.push(`${values_part}: value ${index} does not have one value per key`);
    }
  }
  return { issues, values: rich_values.length };
}

/** The problems Excel would repair in the cell and value metadata of unzipped `files`. */
export function cellMetadataProblems(files: Files): string[] {
  const parts = partsByContentType(files);
  const metadata_part = parts.get(METADATA_CONTENT)?.[0] ?? "xl/metadata.xml";
  const metadata = part_xml(files, parts.get(METADATA_CONTENT)?.[0]);
  const rich = rich_value_issues(files, parts);
  const issues = [...rich.issues];
  const cell_blocks = counted(metadata_part, metadata, "cellMetadata", "bk", issues).length;
  const blocks = metadata ? value_blocks(metadata_part, metadata, issues) : [];
  for (const part of parts.get(WORKSHEET_CONTENT) ?? []) {
    const root = part_xml(files, part);
    const sheet_data = root ? xmlChild(root, "sheetData") : undefined;
    for (const element of sheet_data ? xmlChildren(sheet_data, "row") : []) {
      for (const cell of sheetRowFromElement(element).cells) {
        const name = cell.r ?? "?";
        if (cell.cm !== undefined && !(Number(cell.cm) >= 1 && Number(cell.cm) <= cell_blocks)) {
          issues.push(`${part}: cell ${name} has cm ${cell.cm}, past ${cell_blocks} blocks`);
        }
        if (cell.vm === undefined) continue;
        const block = blocks[Number(cell.vm) - 1];
        if (block === undefined) {
          issues.push(`${part}: cell ${name} has vm ${cell.vm}, past ${blocks.length} blocks`);
        } else if (typeof block === "string") {
          issues.push(`${metadata_part}: ${block}, which cell ${name} names`);
        } else if (block >= rich.values) {
          issues.push(`${part}: cell ${name} names rich value ${block}, past ${rich.values}`);
        }
      }
    }
  }
  return issues;
}
