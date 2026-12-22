import type { MergeRange } from "@sheetwrite/core";

import { parseCellRect } from "./cell-reference.js";
import { boundedErrorText } from "./resources.js";
import { decodeXstring, type XmlElement, xmlChildren, xmlLocalName } from "./xml.js";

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
