import type {
  PictureAnchor,
  PictureCell,
  SheetPicture,
  SheetSnapshot,
  WorkbookMedia,
} from "@sheetwrite/core";
import {
  MAX_ALT_TEXT,
  MAX_PICTURES_PER_SHEET,
  MAX_WORKBOOK_MEDIA,
  MAX_WORKBOOK_MEDIA_BYTES,
  mediaByteLength,
  mediaId,
  readImageHeader,
  sanitizePicture,
} from "@sheetwrite/core/codec";

import { DEFAULT_COLUMN_PIXELS, DEFAULT_ROW_PIXELS, EMU_PER_PIXEL } from "./chart-xml.js";
import { MAX_COLUMNS, MAX_ROWS, readDrawingAnchor } from "./drawing-anchor.js";
import { type OpcPackage, type OpcRelationship, relationshipTypeMatches } from "./opc.js";
import { DECORATIVE_URI, SVG_BLIP_URI } from "./picture-write.js";
import {
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
  xmlDescendants,
  xmlLocalName,
} from "./xml.js";

/** The images and pictures read so far, which the workbook's limits count. */
export interface PictureReadState {
  readonly media: Map<string, WorkbookMedia>;
}

/** A picture read from a drawing, and the image parts it took into the model. */
export interface PictureRead {
  readonly picture: SheetPicture;
  readonly targets: readonly string[];
}

/** Whether a drawing anchor holds a picture directly, not in a group. */
export function isPictureAnchor(anchor: XmlElement): boolean {
  return xmlChild(anchor, "pic") !== undefined;
}

function emu_pixels(value: string | undefined): number {
  return Number(value ?? Number.NaN) / EMU_PER_PIXEL;
}

function inside(value: number, limit: number): boolean {
  return Number.isSafeInteger(value) && value >= 0 && value < limit;
}

/** A corner cell of an anchor, or undefined when it is off Excel's grid. */
function read_cell(element: XmlElement | undefined): PictureCell | undefined {
  if (!element) return undefined;
  const number = (name: string) => Number(xmlChild(element, name)?.text ?? Number.NaN);
  const row = number("row");
  const col = number("col");
  const offset_x = number("colOff") / EMU_PER_PIXEL;
  const offset_y = number("rowOff") / EMU_PER_PIXEL;
  if (!inside(row, MAX_ROWS) || !inside(col, MAX_COLUMNS)) return undefined;
  if (!(offset_x >= 0) || !(offset_y >= 0)) return undefined;
  return { row, col, offsetX: offset_x, offsetY: offset_y };
}

/** Where a cell's top-left corner is on the sheet, in pixels, from its stored widths and heights. */
function cell_origin(sheet: SheetSnapshot, cell: PictureCell): { x: number; y: number } {
  let x = cell.col * DEFAULT_COLUMN_PIXELS + cell.offsetX;
  for (let index = 0; index < Math.min(cell.col, sheet.columns.length); index++) {
    const width = sheet.columns[index]?.width;
    if (width !== undefined) x += width - DEFAULT_COLUMN_PIXELS;
  }
  let y = cell.row * DEFAULT_ROW_PIXELS + cell.offsetY;
  for (const [index, meta] of sheet.rowMeta ?? []) {
    if (index < cell.row && meta.height !== undefined) y += meta.height - DEFAULT_ROW_PIXELS;
  }
  return { x, y };
}

/**
 * The anchor of a picture in Sheetwrite's terms, as Excel's Placement reads
 * it: a two-cell anchor's `editAs` (two-cell by default), a one-cell anchor,
 * or an absolute one. Undefined when a corner is off the grid or the size
 * is not positive.
 */
function read_anchor(element: XmlElement, sheet: SheetSnapshot): PictureAnchor | undefined {
  const kind = xmlLocalName(element.name);
  if (kind === "absoluteAnchor") {
    const position = xmlChild(element, "pos");
    const extent = xmlChild(element, "ext");
    const anchor = {
      kind: "absolute" as const,
      x: emu_pixels(position && xmlAttribute(position, "x")),
      y: emu_pixels(position && xmlAttribute(position, "y")),
      width: emu_pixels(extent && xmlAttribute(extent, "cx")),
      height: emu_pixels(extent && xmlAttribute(extent, "cy")),
    };
    return anchor.x >= 0 && anchor.y >= 0 && anchor.width > 0 && anchor.height > 0
      ? anchor
      : undefined;
  }
  const from = read_cell(xmlChild(element, "from"));
  const box = readDrawingAnchor(element, sheet);
  if (!from || !box || !(box.width > 0) || !(box.height > 0)) return undefined;
  const edit_as = kind === "twoCellAnchor" ? (xmlAttribute(element, "editAs") ?? "twoCell") : "";
  if (kind === "oneCellAnchor" || edit_as === "oneCell") {
    return { kind: "oneCell", from, width: box.width, height: box.height };
  }
  if (edit_as === "absolute") {
    return { kind: "absolute", ...cell_origin(sheet, from), width: box.width, height: box.height };
  }
  const to = read_cell(xmlChild(element, "to"));
  return to ? { kind: "twoCell", from, to } : undefined;
}

/** The extension of `parent`'s `a:extLst` with `uri`. */
function extension(parent: XmlElement | undefined, uri: string): XmlElement | undefined {
  const list = parent && xmlChild(parent, "extLst");
  return list && xmlChildren(list, "ext").find((entry) => xmlAttribute(entry, "uri") === uri);
}

/** Whether a blip fill shows only part of its image, which a picture here cannot. */
function is_cropped(fill: XmlElement): boolean {
  const source = xmlChild(fill, "srcRect");
  return (
    source !== undefined &&
    ["l", "t", "r", "b"].some((side) => Number(xmlAttribute(source, side) ?? 0) !== 0)
  );
}

/** An image part: its bytes, its format and size from its own header, and its part name. */
interface ImagePart {
  readonly bytes: Uint8Array<ArrayBuffer>;
  readonly type: WorkbookMedia["type"];
  readonly width: number;
  readonly height: number;
  readonly target: string;
}

/**
 * The image part relationship `id` names, when it is one Sheetwrite shows
 * (PNG, JPEG, GIF, WebP or SVG) within a picture's limits.
 */
async function image_part(
  package_file: OpcPackage,
  relationships: readonly OpcRelationship[],
  id: string | undefined,
): Promise<ImagePart | undefined> {
  const relationship = relationships.find(
    (entry) => entry.id === id && !entry.external && relationshipTypeMatches(entry.type, "image"),
  );
  if (!relationship) return undefined;
  const bytes = Uint8Array.from(await package_file.readBytes(relationship.target));
  const header = readImageHeader(bytes);
  if (!header || header.type === "image/bmp") return undefined;
  return { bytes, ...header, type: header.type, target: relationship.target };
}

/**
 * The image a picture shows, as workbook media: an SVG with the PNG Excel
 * stores beside it, or a PNG, JPEG or GIF alone. Every part is read
 * as untrusted: its format and size come from its own header, never from
 * the file name or content type.
 */
async function read_media(
  package_file: OpcPackage,
  relationships: readonly OpcRelationship[],
  blip: XmlElement,
): Promise<{ media: WorkbookMedia; targets: string[] } | undefined> {
  const shown = await image_part(package_file, relationships, xmlAttribute(blip, "embed"));
  // The blip itself is the rendition every reader shows, never an SVG. A
  // WebP blip, which Excel cannot draw, came from another application and
  // stays a kept part, written back as that application wrote it.
  if (!shown || shown.type === "image/svg+xml" || shown.type === "image/webp") return undefined;
  const svg_blip = extension(blip, SVG_BLIP_URI);
  const svg_element = svg_blip && xmlChild(svg_blip, "svgBlip");
  const svg =
    svg_element &&
    (await image_part(package_file, relationships, xmlAttribute(svg_element, "embed")));
  // An SVG keeps its PNG as its fallback; any other rendition shows alone.
  if (svg?.type === "image/svg+xml" && shown.type === "image/png") {
    return {
      media: {
        id: await mediaId(svg.bytes),
        type: svg.type,
        data: svg.bytes.toBase64(),
        width: svg.width,
        height: svg.height,
        fallback: shown.bytes.toBase64(),
      },
      targets: [shown.target, svg.target],
    };
  }
  return {
    media: {
      id: await mediaId(shown.bytes),
      type: shown.type,
      data: shown.bytes.toBase64(),
      width: shown.width,
      height: shown.height,
    },
    targets: [shown.target],
  };
}

/** A picture's name, when Sheetwrite can keep it: 1 to 255 characters, none a control character. */
function picture_name(value: string | undefined): string | undefined {
  if (!value || value.length > 255) return undefined;
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index);
    // C0, DEL and C1.
    if (code < 0x20 || (code >= 0x7f && code <= 0x9f)) return undefined;
  }
  return value;
}

/**
 * Read one drawing anchor that holds a picture, or undefined when it stays a
 * kept part: a linked, cropped or rotated picture, an image in a format or
 * of a size Sheetwrite does not show, or one past the workbook's limits.
 */
export async function readPicture(
  package_file: OpcPackage,
  relationships: readonly OpcRelationship[],
  anchor: XmlElement,
  sheet: SheetSnapshot,
  sheet_number: number,
  /** The pictures the sheet holds already, which its limit counts. */
  count: number,
  state: PictureReadState,
  extend_sheet: (sheet: SheetSnapshot, row: number, col: number) => void,
): Promise<PictureRead | undefined> {
  const pic = xmlChild(anchor, "pic");
  const fill = pic && xmlChild(pic, "blipFill");
  const blip = fill && xmlChild(fill, "blip");
  if (!pic || !fill || !blip || xmlAttribute(blip, "link") !== undefined || is_cropped(fill)) {
    return undefined;
  }
  // A turned or flipped picture would lose its turn.
  const frame = [...xmlDescendants(pic, "xfrm")][0];
  if (
    frame &&
    (Number(xmlAttribute(frame, "rot") ?? 0) !== 0 ||
      xmlBoolean(xmlAttribute(frame, "flipH")) ||
      xmlBoolean(xmlAttribute(frame, "flipV")))
  ) {
    return undefined;
  }
  if (count >= MAX_PICTURES_PER_SHEET) return undefined;
  const picture_anchor = read_anchor(anchor, sheet);
  if (!picture_anchor) return undefined;
  const read = await read_media(package_file, relationships, blip);
  if (!read) return undefined;
  if (!state.media.has(read.media.id)) {
    const media = [...state.media.values(), read.media];
    if (media.length > MAX_WORKBOOK_MEDIA || mediaByteLength(media) > MAX_WORKBOOK_MEDIA_BYTES) {
      return undefined;
    }
  }

  const properties = xmlChild(pic, "nvPicPr");
  const names = properties && xmlChild(properties, "cNvPr");
  const locks = properties && [...xmlDescendants(properties, "picLocks")][0];
  const description = names && xmlAttribute(names, "descr");
  const decorative = extension(names, DECORATIVE_URI);
  const decorative_mark = decorative && xmlChild(decorative, "decorative");
  const name = picture_name(names && xmlAttribute(names, "name"));
  const picture = sanitizePicture({
    // As an imported chart's: stable for the same file, unique in the workbook.
    id: `xlsx-picture-${sheet_number}-${count + 1}`,
    media: read.media.id,
    anchor: picture_anchor,
    ...(name === undefined ? {} : { name }),
    ...(description ? { altText: description.slice(0, MAX_ALT_TEXT) } : {}),
    ...(decorative_mark && xmlBoolean(xmlAttribute(decorative_mark, "val"))
      ? { decorative: true }
      : {}),
    // Excel locks an inserted picture's proportions; only an unlocked one says so.
    ...(locks && xmlBoolean(xmlAttribute(locks, "noChangeAspect"))
      ? {}
      : { lockAspectRatio: false }),
  });
  if (!picture) return undefined;

  // The sheet grows to hold the cells the picture's corners sit in.
  if (picture.anchor.kind !== "absolute") {
    const { from } = picture.anchor;
    const corner = picture.anchor.kind === "twoCell" ? picture.anchor.to : from;
    extend_sheet(sheet, Math.max(from.row, corner.row), Math.max(from.col, corner.col));
  }
  if (!state.media.has(read.media.id)) state.media.set(read.media.id, read.media);
  return { picture, targets: read.targets };
}
