import type { ChartAnchor, SheetSnapshot } from "@sheetwrite/core";

import { DEFAULT_COLUMN_PIXELS, DEFAULT_ROW_PIXELS, EMU_PER_PIXEL } from "./chart-xml.js";
import { type XmlElement, xmlAttribute, xmlChild, xmlLocalName } from "./xml.js";

/** Excel's last row and column; references past them are not cell ranges. */
export const MAX_ROWS = 1_048_576;
export const MAX_COLUMNS = 16_384;

function anchor_number(element: XmlElement | undefined, name: string): number {
  const node = element && xmlChild(element, name);
  return Number(node?.text ?? Number.NaN);
}

/** The first element named `name` under `element`, depth first. */
function first_descendant(element: XmlElement, name: string): XmlElement | undefined {
  for (const node of element.children) {
    const found = xmlLocalName(node.name) === name ? node : first_descendant(node, name);
    if (found) return found;
  }
  return undefined;
}

/** Pixel anchor of a one- or two-cell anchor; absolute anchors have no cell and stay preserved. */
export function readDrawingAnchor(
  element: XmlElement,
  sheet: SheetSnapshot,
): ChartAnchor | undefined {
  const from = xmlChild(element, "from");
  if (!from) return undefined;

  const row = anchor_number(from, "row");
  const col = anchor_number(from, "col");
  // Bounded before the sheet grows to hold the anchor cell.
  const inside_sheet = (value: number, limit: number) =>
    Number.isSafeInteger(value) && value >= 0 && value < limit;
  if (!inside_sheet(row, MAX_ROWS) || !inside_sheet(col, MAX_COLUMNS)) return undefined;
  const offset_x = anchor_number(from, "colOff") / EMU_PER_PIXEL;
  const offset_y = anchor_number(from, "rowOff") / EMU_PER_PIXEL;
  // One-cell anchors carry `xdr:ext`. A two-cell anchor from LibreOffice also
  // gives the frame size in `a:ext`; Excel writes zero there.
  const frame = first_descendant(element, "xfrm");
  const frame_extent = frame && xmlChild(frame, "ext");
  const extents = [xmlChild(element, "ext"), frame_extent].map((extent) => ({
    width: Number(extent && xmlAttribute(extent, "cx")) / EMU_PER_PIXEL,
    height: Number(extent && xmlAttribute(extent, "cy")) / EMU_PER_PIXEL,
  }));
  const extent = extents.find(({ width, height }) => width > 0 && height > 0);
  if (extent) return { row, col, offsetX: offset_x, offsetY: offset_y, ...extent };

  // Otherwise the size follows the widths and heights of the spanned columns and rows.
  const to = xmlChild(element, "to");
  let width = anchor_number(to, "colOff") / EMU_PER_PIXEL - offset_x;
  let height = anchor_number(to, "rowOff") / EMU_PER_PIXEL - offset_y;
  const last_col = anchor_number(to, "col");
  const last_row = anchor_number(to, "row");
  if (!inside_sheet(last_col, MAX_COLUMNS) || !inside_sheet(last_row, MAX_ROWS)) return undefined;
  // Only stored columns and rows can differ from the default dimensions.
  // Full-sheet spans must not walk all the implicit cells.
  width += (last_col - col) * DEFAULT_COLUMN_PIXELS;
  for (let index = col; index < Math.min(last_col, sheet.columns.length); index++) {
    const column_width = sheet.columns[index]?.width;
    if (column_width !== undefined) width += column_width - DEFAULT_COLUMN_PIXELS;
  }

  height += (last_row - row) * DEFAULT_ROW_PIXELS;
  for (const [index, meta] of sheet.rowMeta ?? []) {
    if (index >= row && index < last_row && meta.height !== undefined) {
      height += meta.height - DEFAULT_ROW_PIXELS;
    }
  }

  return { row, col, offsetX: offset_x, offsetY: offset_y, width, height };
}
