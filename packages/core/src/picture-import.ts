// Turns untrusted image bytes (a pasted or dropped file, a picked one, an
// XLSX part) into workbook media. Loaded the first time a picture is
// inserted, so a grid that never shows one never downloads it.
//
// Each image passes, in order: a byte ceiling before it is read, the format
// sniffed from its magic bytes, its pixel size from the header, then a full
// decode, which the browser runs off the main thread. A bitmap is stored as
// the PNG it converts to, as Excel stores one. SVG is never parsed into the
// document: it only ever shows through an image element, which runs no
// script and loads nothing else.

import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { isPictureSized, MAX_PICTURE_BYTES, sniffImageHeader } from "./picture-bytes.js";
import { mediaId } from "./picture-digest.js";
import type { CellAddress } from "./types/coordinates.js";
import type { SheetPicture, WorkbookMedia } from "./types/picture.js";

/** Bytes, a file or a blob of image data. */
export type PictureSource = Blob | ArrayBuffer | Uint8Array;

type Bytes = Uint8Array<ArrayBuffer>;

function refuse(reason: "type" | "size" | "decode", detail: string): SheetwriteError {
  const message =
    reason === "size"
      ? errorMessage(
          "picture-too-large",
          "Sheetwrite: the picture is larger than 5 MB or 16,384 pixels on a side",
        )
      : reason === "type"
        ? errorMessage(
            "picture-type-unsupported",
            "Sheetwrite: the file is not a PNG, JPEG, GIF, WebP, BMP or SVG picture",
          )
        : errorMessage("picture-unreadable", "Sheetwrite: the picture could not be read");
  return new SheetwriteError("invalid-picture", "picture-insert", message, {
    context: { reason, detail },
  });
}

async function bytes_of(source: PictureSource): Promise<Bytes> {
  const size = source instanceof Blob ? source.size : source.byteLength;
  // A file's size is known before it is read.
  if (size > MAX_PICTURE_BYTES) throw refuse("size", "bytes");
  if (source instanceof Blob) return new Uint8Array(await source.arrayBuffer());
  // A private copy: the caller may reuse its buffer.
  return source instanceof ArrayBuffer ? new Uint8Array(source.slice(0)) : Uint8Array.from(source);
}

/**
 * Decode a bitmap fully, so a broken image is refused here rather than
 * shown broken. An SVG decodes as its fallback is drawn ({@link svg_png}).
 */
async function decode(blob: Blob): Promise<void> {
  try {
    const bitmap = await createImageBitmap(blob);
    bitmap.close();
  } catch (error) {
    throw refuse("decode", error instanceof Error ? error.name : "decode");
  }
}

/** A bitmap as PNG, as Excel stores an inserted bitmap. */
async function bmp_to_png(bytes: Bytes): Promise<Bytes> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(new Blob([bytes], { type: "image/bmp" }));
  } catch (error) {
    throw refuse("decode", error instanceof Error ? error.name : "decode");
  }
  try {
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const context = canvas.getContext("2d");
    if (!context) throw refuse("decode", "canvas");
    context.drawImage(bitmap, 0, 0);
    const png = await canvas.convertToBlob({ type: "image/png" });
    if (png.size > MAX_PICTURE_BYTES) throw refuse("size", "png");
    return new Uint8Array(await png.arrayBuffer());
  } finally {
    bitmap.close();
  }
}

let fallback_id = 0;

/** A new picture ID, unique on any sheet. */
export function createPictureId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return `picture-${crypto.randomUUID()}`;
  }
  fallback_id += 1;
  return `picture-${Date.now().toString(36)}-${fallback_id.toString(36)}`;
}

/** The next free "Picture N" name on a sheet, as Excel names an inserted picture. */
export function nextPictureName(pictures: readonly SheetPicture[] | undefined): string {
  let highest = 0;
  for (const picture of pictures ?? []) {
    const match = /^Picture (\d+)$/.exec(picture.name ?? "");
    if (match?.[1] !== undefined) highest = Math.max(highest, Number(match[1]));
  }
  return `Picture ${highest + 1}`;
}

/** Where a picture goes and what it is called, as `insertPicture` takes them. */
export interface PicturePlacement {
  /** The cell of its top-left corner. */
  readonly at: CellAddress;
  /** The pictures already on its sheet, which its name follows. */
  readonly pictures: readonly SheetPicture[] | undefined;
  /** The size of the visible cells in document pixels, which a large image is scaled to fit. */
  readonly visible: { readonly width: number; readonly height: number };
  /** Where in the cell its corner is, in document pixels; default 0. */
  readonly offsetX?: number;
  readonly offsetY?: number;
  readonly altText?: string;
  readonly name?: string;
}

/**
 * The media and picture that insert `source` at `placement`, as Excel's
 * Insert › Pictures does: at the image's own size, scaled down to fit the
 * visible cells, and moving with its cell but keeping its size.
 */
export async function planPictureInsert(
  source: PictureSource,
  placement: PicturePlacement,
): Promise<{ media: WorkbookMedia; picture: SheetPicture }> {
  const media = await read_picture(source);
  const { at, visible } = placement;
  const scale =
    visible.width > 0 && visible.height > 0
      ? Math.min(1, visible.width / media.width, visible.height / media.height)
      : 1;
  const picture: SheetPicture = {
    id: createPictureId(),
    media: media.id,
    anchor: {
      kind: "oneCell",
      from: {
        row: at.row,
        col: at.col,
        offsetX: Math.max(0, Math.round(placement.offsetX ?? 0)),
        offsetY: Math.max(0, Math.round(placement.offsetY ?? 0)),
      },
      width: Math.max(1, Math.round(media.width * scale)),
      height: Math.max(1, Math.round(media.height * scale)),
    },
    name: placement.name ?? nextPictureName(placement.pictures),
    ...(placement.altText === undefined ? {} : { altText: placement.altText }),
  };
  return { media, picture };
}

/**
 * A picture's image as PNG, the image format every application pastes from
 * the clipboard. A PNG is its own bytes; any other format is drawn once at
 * its own size and encoded.
 */
export async function pictureAsPng(media: WorkbookMedia): Promise<Blob> {
  // An SVG's fallback is that PNG, drawn once already.
  if (media.fallback !== undefined) {
    return new Blob([Uint8Array.fromBase64(media.fallback)], { type: "image/png" });
  }
  const bytes = Uint8Array.fromBase64(media.data);
  if (media.type === "image/png") return new Blob([bytes], { type: "image/png" });
  const source = new Blob([bytes], { type: media.type });
  let drawable: ImageBitmap | HTMLImageElement;
  if (media.type === "image/svg+xml") {
    // An SVG draws only through an image element.
    const image = new Image(media.width, media.height);
    const url = URL.createObjectURL(source);
    try {
      image.src = url;
      await image.decode();
    } finally {
      URL.revokeObjectURL(url);
    }
    drawable = image;
  } else {
    drawable = await createImageBitmap(source);
  }
  const canvas = new OffscreenCanvas(media.width, media.height);
  const context = canvas.getContext("2d");
  if (!context) throw refuse("decode", "canvas");
  context.drawImage(drawable, 0, 0, media.width, media.height);
  if (drawable instanceof ImageBitmap) drawable.close();
  return canvas.convertToBlob({ type: "image/png" });
}

/**
 * Validate and decode an untrusted image and return it as workbook media,
 * or throw a `SheetwriteError` with code `invalid-picture` whose
 * `context.reason` is `type`, `size` or `decode`.
 */
async function read_picture(source: PictureSource): Promise<WorkbookMedia> {
  let bytes = await bytes_of(source);
  let header = sniffImageHeader(bytes);
  if (!header) throw refuse("type", "header");
  if (!isPictureSized(header, bytes.length)) throw refuse("size", "header");
  if (header.type === "image/bmp") {
    bytes = await bmp_to_png(bytes);
    header = sniffImageHeader(bytes);
  }
  if (!header || header.type === "image/bmp" || !isPictureSized(header, bytes.length)) {
    throw refuse("decode", "png");
  }

  const type = header.type;
  // Drawing an SVG's fallback decodes it in full; anything else decodes alone.
  const fallback = type === "image/svg+xml" ? await svg_png(bytes, header) : null;
  if (!fallback) await decode(new Blob([bytes], { type }));
  return {
    id: await mediaId(bytes),
    type,
    data: bytes.toBase64(),
    width: header.width,
    height: header.height,
    ...(fallback ? { fallback: fallback.toBase64() } : {}),
  };
}

/** The longest side of an SVG's PNG rendition: sharp at the sizes a picture shows, and small. */
const MAX_FALLBACK_SIDE = 2048;

/**
 * An SVG drawn once as PNG, at its own size or smaller in proportion: the
 * rendition Excel shows where it has no SVG, as Excel stores one beside
 * every SVG it inserts.
 */
async function svg_png(bytes: Bytes, size: { width: number; height: number }): Promise<Bytes> {
  const scale = Math.min(1, MAX_FALLBACK_SIDE / Math.max(size.width, size.height, 1));
  const width = Math.max(1, Math.round(size.width * scale));
  const height = Math.max(1, Math.round(size.height * scale));
  // An SVG decodes only through an image element.
  const image = new Image(width, height);
  const url = URL.createObjectURL(new Blob([bytes], { type: "image/svg+xml" }));
  try {
    image.src = url;
    await image.decode();
  } catch (error) {
    throw refuse("decode", error instanceof Error ? error.name : "decode");
  } finally {
    URL.revokeObjectURL(url);
  }
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  if (!context) throw refuse("decode", "canvas");
  context.drawImage(image, 0, 0, width, height);
  const png = await canvas.convertToBlob({ type: "image/png" });
  if (png.size > MAX_PICTURE_BYTES) throw refuse("size", "png");
  return new Uint8Array(await png.arrayBuffer());
}
