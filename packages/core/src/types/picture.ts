// Pictures: images that float over a worksheet, as Excel's Insert › Pictures
// places them. The bytes live once in `Workbook.media`, keyed by their
// digest, and each picture names its media, so copies of a picture and the
// same image pasted twice share one entry.

import type { SheetId } from "./coordinates.js";

/** The image formats a picture shows. Bitmaps (BMP) are stored as PNG, as Excel stores them. */
export type PictureMediaType =
  | "image/png"
  | "image/jpeg"
  | "image/gif"
  | "image/webp"
  | "image/svg+xml";

/** One image of the workbook, shared by every picture that shows it. */
export interface WorkbookMedia {
  /** `sha256-` and the lowercase hex SHA-256 of the decoded bytes. */
  id: string;
  /** The format, read from the bytes themselves, never from a file name. */
  type: PictureMediaType;
  /** The bytes, base64. */
  data: string;
  /** Intrinsic width in pixels, read from the image's header. */
  width: number;
  /** Intrinsic height in pixels, read from the image's header. */
  height: number;
  /**
   * The PNG rendition, base64, of an SVG or a WebP, formats Excel does not
   * show: Excel shows the PNG, and an XLSX file carries it in place of a
   * WebP and beside an SVG. The insert draws it; an XLSX import keeps an
   * SVG's. Only `image/svg+xml` and `image/webp` media have one.
   */
  fallback?: string;
}

/** A corner of a picture, as a cell and a distance into it, in CSS pixels. */
export interface PictureCell {
  /** 0-based row of the cell. */
  row: number;
  /** 0-based column of the cell. */
  col: number;
  /** Distance from the cell's left edge, in CSS pixels; 0 or more. */
  offsetX: number;
  /** Distance from the cell's top edge, in CSS pixels; 0 or more. */
  offsetY: number;
}

/**
 * Where a picture sits, as Excel's Format Picture › Properties sets it:
 *
 * - `twoCell`: Move and size with cells. Both corners belong to cells, so
 *   resizing or inserting rows and columns under it stretches it.
 * - `oneCell`: Move but don't size with cells, Excel's default for a
 *   picture. The top-left corner moves with its cell; the size stays.
 * - `absolute`: Don't move or size with cells.
 */
export type PictureAnchor =
  | { kind: "twoCell"; from: PictureCell; to: PictureCell }
  | { kind: "oneCell"; from: PictureCell; width: number; height: number }
  | { kind: "absolute"; x: number; y: number; width: number; height: number };

/** A picture on a worksheet. */
export interface SheetPicture {
  /** Stable ID, unique on its sheet. */
  id: string;
  /** `WorkbookMedia.id` of the image it shows. */
  media: string;
  /** Where it sits, and how row and column edits move it. */
  anchor: PictureAnchor;
  /** Excel's picture name, such as "Picture 1", as the Selection Pane lists it. */
  name?: string;
  /** Excel's Alt Text: what a screen reader says for the picture. Plain text. */
  altText?: string;
  /** Alt Text › Mark as decorative: screen readers skip the picture. */
  decorative?: boolean;
  /** Excel's Lock aspect ratio; absent is locked, as Excel inserts pictures. */
  lockAspectRatio?: boolean;
}

/** A picture's address: its ID and sheet. */
export interface PictureRef {
  readonly sheet: SheetId;
  readonly id: string;
}
