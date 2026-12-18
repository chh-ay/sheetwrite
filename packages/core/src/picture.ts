// Pictures and their media: the checks that every picture and image passes
// before the document holds it, and how a picture follows row and column
// edits, as Excel's Format Picture › Properties says it should.

import type { ChartAxisEdit } from "./chart-definition.js";
import { MAX_PICTURE_BYTES, readImageHeader } from "./picture-bytes.js";
import { dataProperties, hasControlCharacters } from "./plain-data.js";
import { moveIndex } from "./store/ranges.js";
import type { Sheet } from "./types/document.js";
import type {
  PictureAnchor,
  PictureCell,
  PictureMediaType,
  SheetPicture,
  WorkbookMedia,
} from "./types/picture.js";

/** Most pictures one sheet may hold. */
export const MAX_PICTURES_PER_SHEET = 1_000;
/** Most images one workbook may hold. */
export const MAX_WORKBOOK_MEDIA = 1_000;
/** Most bytes of image data one workbook may hold, as kept XLSX parts are bounded. */
export const MAX_WORKBOOK_MEDIA_BYTES = 64 * 1024 * 1024;

/**
 * The clipboard format that tells a grid's own copied picture from any other
 * image, where the browser keeps web formats (Chromium); elsewhere a paste of
 * it is a paste of its image.
 */
export const PICTURE_TOKEN_TYPE = "web application/x-sheetwrite-picture";
/** Longest picture ID or name; Excel's object names stop at 255 characters. */
const MAX_PICTURE_TEXT = 255;
/**
 * The longest alt text a picture can carry, in characters. The Alt Text
 * dialog takes no more than this, a picture record with longer alt text is
 * not a valid picture, and a longer description in an XLSX file is cut to
 * this length when the workbook opens.
 */
export const MAX_ALT_TEXT = 4_096;
/** Largest distance into a cell, or picture side, in CSS pixels; the largest canvas edge. */
const MAX_CELL_PIXELS = 32_767;
/** Largest absolute position on a sheet, in CSS pixels. */
const MAX_SHEET_PIXELS = 1_000_000_000;

const MEDIA_ID = /^sha256-[0-9a-f]{64}$/;
const MEDIA_TYPES: ReadonlySet<unknown> = new Set<PictureMediaType>([
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/svg+xml",
]);
const MEDIA_KEYS = new Set(["id", "type", "data", "width", "height", "fallback"]);
const PICTURE_KEYS = new Set([
  "id",
  "media",
  "anchor",
  "name",
  "altText",
  "decorative",
  "lockAspectRatio",
]);
const CELL_KEYS = new Set(["row", "col", "offsetX", "offsetY"]);
const TWO_CELL_KEYS = new Set(["kind", "from", "to"]);
const ONE_CELL_KEYS = new Set(["kind", "from", "width", "height"]);
const ABSOLUTE_KEYS = new Set(["kind", "x", "y", "width", "height"]);

function is_text(value: unknown, max: number): value is string {
  return (
    typeof value === "string" &&
    value.length > 0 &&
    value.length <= max &&
    !hasControlCharacters(value)
  );
}

function is_index(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function is_pixels(value: unknown, max: number, positive: boolean): value is number {
  return (
    typeof value === "number" &&
    Number.isFinite(value) &&
    (positive ? value > 0 : value >= 0) &&
    value <= max
  );
}

function sanitize_cell(value: unknown): PictureCell | null {
  const cell = dataProperties(value, CELL_KEYS);
  if (
    !cell ||
    !is_index(cell.row) ||
    !is_index(cell.col) ||
    !is_pixels(cell.offsetX, MAX_CELL_PIXELS, false) ||
    !is_pixels(cell.offsetY, MAX_CELL_PIXELS, false)
  ) {
    return null;
  }
  return { row: cell.row, col: cell.col, offsetX: cell.offsetX, offsetY: cell.offsetY };
}

/** Whether `to` is at or after `from` on both axes, so the picture has no negative side. */
function cells_ordered(from: PictureCell, to: PictureCell): boolean {
  const rows = to.row > from.row || (to.row === from.row && to.offsetY >= from.offsetY);
  const cols = to.col > from.col || (to.col === from.col && to.offsetX >= from.offsetX);
  return rows && cols;
}

function sanitize_anchor(value: unknown): PictureAnchor | null {
  const kind = typeof value === "object" && value !== null ? Reflect.get(value, "kind") : null;
  if (kind === "twoCell") {
    const record = dataProperties(value, TWO_CELL_KEYS);
    const from = record && sanitize_cell(record.from);
    const to = record && sanitize_cell(record.to);
    return from && to && cells_ordered(from, to) ? { kind, from, to } : null;
  }
  if (kind === "oneCell") {
    const record = dataProperties(value, ONE_CELL_KEYS);
    const from = record && sanitize_cell(record.from);
    if (
      !record ||
      !from ||
      !is_pixels(record.width, MAX_CELL_PIXELS, true) ||
      !is_pixels(record.height, MAX_CELL_PIXELS, true)
    ) {
      return null;
    }
    return { kind, from, width: record.width, height: record.height };
  }
  if (kind === "absolute") {
    const record = dataProperties(value, ABSOLUTE_KEYS);
    if (
      !record ||
      !is_pixels(record.x, MAX_SHEET_PIXELS, false) ||
      !is_pixels(record.y, MAX_SHEET_PIXELS, false) ||
      !is_pixels(record.width, MAX_CELL_PIXELS, true) ||
      !is_pixels(record.height, MAX_CELL_PIXELS, true)
    ) {
      return null;
    }
    return { kind, x: record.x, y: record.y, width: record.width, height: record.height };
  }
  return null;
}

/**
 * Validate one untrusted picture and return an independent plain copy, or
 * null when a key is missing, unknown, mistyped or out of bounds. Whether
 * its media is in the workbook and its cells on its sheet is checked where
 * the picture is placed (`pictureFitsSheet`).
 */
export function sanitizePicture(value: unknown): SheetPicture | null {
  const record = dataProperties(value, PICTURE_KEYS);
  const anchor = record && sanitize_anchor(record.anchor);
  if (
    !record ||
    !anchor ||
    !is_text(record.id, MAX_PICTURE_TEXT) ||
    typeof record.media !== "string" ||
    !MEDIA_ID.test(record.media) ||
    (record.name !== undefined && !is_text(record.name, MAX_PICTURE_TEXT)) ||
    (record.altText !== undefined &&
      (typeof record.altText !== "string" || record.altText.length > MAX_ALT_TEXT)) ||
    (record.decorative !== undefined && typeof record.decorative !== "boolean") ||
    (record.lockAspectRatio !== undefined && typeof record.lockAspectRatio !== "boolean")
  ) {
    return null;
  }
  // Optional keys keep their value only when present, so copies compare equal.
  return {
    id: record.id,
    media: record.media,
    anchor,
    ...(record.name === undefined ? {} : { name: record.name }),
    ...(record.altText === undefined ? {} : { altText: record.altText }),
    ...(record.decorative === undefined ? {} : { decorative: record.decorative }),
    ...(record.lockAspectRatio === undefined ? {} : { lockAspectRatio: record.lockAspectRatio }),
  };
}

/**
 * Validate one untrusted image: its ID, its base64, and its declared format
 * and size against what its own header says. The bytes are decoded once
 * here and never rewritten. Null when anything disagrees or is out of bounds.
 */
export function sanitizeMedia(value: unknown): WorkbookMedia | null {
  const record = dataProperties(value, MEDIA_KEYS);
  if (
    !record ||
    typeof record.id !== "string" ||
    !MEDIA_ID.test(record.id) ||
    !MEDIA_TYPES.has(record.type) ||
    typeof record.data !== "string" ||
    // Base64 holds three bytes in four characters.
    record.data.length > Math.ceil(MAX_PICTURE_BYTES / 3) * 4 ||
    !is_index(record.width) ||
    !is_index(record.height)
  ) {
    return null;
  }
  let bytes: Uint8Array;
  try {
    bytes = Uint8Array.fromBase64(record.data);
  } catch {
    return null;
  }
  const header = readImageHeader(bytes);
  // A bitmap is stored as the PNG it converts to, never as itself.
  if (
    !header ||
    header.type === "image/bmp" ||
    header.type !== record.type ||
    header.width !== record.width ||
    header.height !== record.height
  ) {
    return null;
  }
  // Only an SVG or a WebP has a fallback, and it must be a PNG within the same limits.
  const { fallback } = record;
  const takes_fallback = header.type === "image/svg+xml" || header.type === "image/webp";
  if (fallback !== undefined && (!takes_fallback || !is_png_base64(fallback))) return null;
  return {
    id: record.id,
    type: header.type,
    data: record.data,
    width: header.width,
    height: header.height,
    ...(fallback === undefined ? {} : { fallback }),
  };
}

/** Whether `value` is base64 of a PNG within the picture limits. */
function is_png_base64(value: unknown): value is string {
  if (typeof value !== "string" || value.length > Math.ceil(MAX_PICTURE_BYTES / 3) * 4) {
    return false;
  }
  try {
    return readImageHeader(Uint8Array.fromBase64(value))?.type === "image/png";
  } catch {
    return false;
  }
}

/** Bytes of image data that `media` holds, its fallbacks too, from their base64 lengths. */
export function mediaByteLength(media: readonly WorkbookMedia[]): number {
  let total = 0;
  for (const entry of media) {
    total += Math.floor((entry.data.length * 3) / 4);
    if (entry.fallback !== undefined) total += Math.floor((entry.fallback.length * 3) / 4);
  }
  return total;
}

/** The cells that hold a picture's corners, when its anchor has cells. */
export function pictureAnchorCells(anchor: PictureAnchor): PictureCell[] {
  if (anchor.kind === "twoCell") return [anchor.from, anchor.to];
  if (anchor.kind === "oneCell") return [anchor.from];
  return [];
}

/**
 * Whether `picture` may sit on `sheet` in a workbook holding `media`: its
 * image is there, and its corners are on the sheet's cells. A sheet emptied
 * by row deletion keeps its pictures at the origin.
 */
export function pictureFitsSheet(
  picture: SheetPicture,
  sheet: Pick<Sheet, "rowCount" | "columns">,
  media: readonly WorkbookMedia[] | undefined,
): boolean {
  if (!media?.some((entry) => entry.id === picture.media)) return false;
  return pictureAnchorCells(picture.anchor).every(
    (cell) =>
      cell.row < Math.max(1, sheet.rowCount) && cell.col < Math.max(1, sheet.columns.length),
  );
}

/** The index of `index` after one edit of its axis; a deleted index pins at the deletion. */
function rebase_index(index: number, edit: ChartAxisEdit): { index: number; deleted: boolean } {
  if (edit.kind === "insert") {
    return { index: index >= edit.at ? index + edit.count : index, deleted: false };
  }
  if (edit.kind === "move") {
    return { index: moveIndex(index, edit.from, edit.count, edit.to), deleted: false };
  }
  if (index < edit.at) return { index, deleted: false };
  if (index >= edit.at + edit.count) return { index: index - edit.count, deleted: false };
  return { index: Math.max(0, Math.min(edit.at, edit.remaining - 1)), deleted: true };
}

/** A corner after one edit; a corner whose cell was deleted moves to the start of the cell after it. */
function rebase_cell(cell: PictureCell, edit: ChartAxisEdit): PictureCell {
  const rows = edit.axis === "row";
  const { index, deleted } = rebase_index(rows ? cell.row : cell.col, edit);
  if (index === (rows ? cell.row : cell.col) && !deleted) return cell;
  if (rows) return { ...cell, row: index, offsetY: deleted ? 0 : cell.offsetY };
  return { ...cell, col: index, offsetX: deleted ? 0 : cell.offsetX };
}

/**
 * `anchor` after one row or column edit of its sheet, as Excel moves a
 * picture: a `twoCell` picture's corners both follow their cells, so rows
 * inserted under it stretch it and deleting them shrinks it; a `oneCell`
 * picture's top-left corner follows its cell; an `absolute` one stays. An
 * unchanged anchor keeps its identity.
 */
export function rebasePictureAnchor(anchor: PictureAnchor, edit: ChartAxisEdit): PictureAnchor {
  if (anchor.kind === "absolute") return anchor;
  const from = rebase_cell(anchor.from, edit);
  if (anchor.kind === "oneCell") return from === anchor.from ? anchor : { ...anchor, from };
  let to = rebase_cell(anchor.to, edit);
  if (from === anchor.from && to === anchor.to) return anchor;
  // A move that takes the rows or columns under the top corner past the
  // bottom one leaves nothing between them.
  if (!cells_ordered(from, to)) to = { ...from };
  return { kind: "twoCell", from, to };
}

/**
 * The pictures of a sheet after one row or column edit of it. An unchanged
 * list keeps its identity, so a list captured for undo stays exact.
 */
export function rebasePictures(pictures: SheetPicture[], edit: ChartAxisEdit): SheetPicture[] {
  let changed = false;
  const next = pictures.map((picture) => {
    const anchor = rebasePictureAnchor(picture.anchor, edit);
    if (anchor === picture.anchor) return picture;
    changed = true;
    return { ...picture, anchor };
  });
  return changed ? next : pictures;
}
