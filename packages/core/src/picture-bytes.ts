// What an image's bytes say about it, read from the header alone: its format
// and its size in pixels. Pictures come from untrusted places (the clipboard,
// a picked or dropped file, an XLSX part, a synced operation), so the format
// is sniffed from the magic bytes, never taken from a file name or a declared
// MIME type, and the size is checked before anything decodes the image.

/** Formats the header reader knows. A bitmap is read so it can be stored as PNG. */
type SniffedImageType =
  | "image/png"
  | "image/jpeg"
  | "image/gif"
  | "image/webp"
  | "image/svg+xml"
  | "image/bmp";

export interface ImageHeader {
  readonly type: SniffedImageType;
  readonly width: number;
  readonly height: number;
}

/** Largest image a picture holds, in bytes; its base64 fits one default transaction. */
export const MAX_PICTURE_BYTES = 5 * 1024 * 1024;
/** Longest side of a picture's image, in pixels. */
const MAX_PICTURE_SIDE = 16_384;
/** Most pixels a picture's image may have, so a decoded copy stays a bounded allocation. */
const MAX_PICTURE_PIXELS = 64 * 1024 * 1024;
/** The size a browser gives an SVG with neither width, height nor viewBox. */
const SVG_DEFAULT_WIDTH = 300;
const SVG_DEFAULT_HEIGHT = 150;

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
/** JPEG start-of-frame markers, which hold the image's size: SOF0 to SOF15 but DHT, JPG and DAC. */
const JPEG_FRAME_MARKERS = new Set([
  0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf,
]);
const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
const SVG_LENGTH = /^\s*([0-9]*\.?[0-9]+)(?:px)?\s*$/;

function ascii(bytes: Uint8Array, at: number, text: string): boolean {
  if (at + text.length > bytes.length) return false;
  for (let index = 0; index < text.length; index++) {
    if (bytes[at + index] !== text.charCodeAt(index)) return false;
  }
  return true;
}

function u16be(bytes: Uint8Array, at: number): number {
  return ((bytes[at] ?? 0) << 8) | (bytes[at + 1] ?? 0);
}

function u16le(bytes: Uint8Array, at: number): number {
  return (bytes[at] ?? 0) | ((bytes[at + 1] ?? 0) << 8);
}

function u24le(bytes: Uint8Array, at: number): number {
  return u16le(bytes, at) | ((bytes[at + 2] ?? 0) << 16);
}

function u32be(bytes: Uint8Array, at: number): number {
  return u16be(bytes, at) * 0x10000 + u16be(bytes, at + 2);
}

function i32le(bytes: Uint8Array, at: number): number {
  return u16le(bytes, at) | (u16le(bytes, at + 2) << 16);
}

function png(bytes: Uint8Array): ImageHeader | null {
  if (bytes.length < 24 || !PNG_SIGNATURE.every((byte, index) => bytes[index] === byte)) {
    return null;
  }
  if (!ascii(bytes, 12, "IHDR")) return null;
  return { type: "image/png", width: u32be(bytes, 16), height: u32be(bytes, 20) };
}

function gif(bytes: Uint8Array): ImageHeader | null {
  if (bytes.length < 10 || !(ascii(bytes, 0, "GIF87a") || ascii(bytes, 0, "GIF89a"))) return null;
  return { type: "image/gif", width: u16le(bytes, 6), height: u16le(bytes, 8) };
}

function webp(bytes: Uint8Array): ImageHeader | null {
  if (bytes.length < 30 || !ascii(bytes, 0, "RIFF") || !ascii(bytes, 8, "WEBP")) return null;
  if (ascii(bytes, 12, "VP8X")) {
    return { type: "image/webp", width: u24le(bytes, 24) + 1, height: u24le(bytes, 27) + 1 };
  }
  if (ascii(bytes, 12, "VP8L")) {
    if (bytes[20] !== 0x2f) return null;
    const b0 = bytes[21] ?? 0;
    const b1 = bytes[22] ?? 0;
    const b2 = bytes[23] ?? 0;
    const b3 = bytes[24] ?? 0;
    return {
      type: "image/webp",
      width: 1 + (((b1 & 0x3f) << 8) | b0),
      height: 1 + (((b3 & 0x0f) << 10) | (b2 << 2) | ((b1 & 0xc0) >> 6)),
    };
  }
  if (ascii(bytes, 12, "VP8 ")) {
    // A key frame's start code, then the 14-bit width and height.
    if (bytes[23] !== 0x9d || bytes[24] !== 0x01 || bytes[25] !== 0x2a) return null;
    return {
      type: "image/webp",
      width: u16le(bytes, 26) & 0x3fff,
      height: u16le(bytes, 28) & 0x3fff,
    };
  }
  return null;
}

function jpeg(bytes: Uint8Array): ImageHeader | null {
  if (bytes.length < 4 || bytes[0] !== 0xff || bytes[1] !== 0xd8) return null;
  let at = 2;
  while (at + 4 <= bytes.length) {
    if (bytes[at] !== 0xff) return null;
    const marker = bytes[at + 1] ?? 0;
    // Fill bytes before a marker, and markers without a length.
    if (marker === 0xff) {
      at += 1;
      continue;
    }
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) {
      at += 2;
      continue;
    }
    if (marker === 0xd9 || marker === 0xda) return null;
    const length = u16be(bytes, at + 2);
    if (length < 2) return null;
    if (JPEG_FRAME_MARKERS.has(marker)) {
      if (at + 9 > bytes.length) return null;
      return { type: "image/jpeg", width: u16be(bytes, at + 7), height: u16be(bytes, at + 5) };
    }
    at += 2 + length;
  }
  return null;
}

function bmp(bytes: Uint8Array): ImageHeader | null {
  if (bytes.length < 26 || !ascii(bytes, 0, "BM")) return null;
  const header_size = u16le(bytes, 14) | (u16le(bytes, 16) << 16);
  if (header_size === 12) {
    return { type: "image/bmp", width: u16le(bytes, 18), height: u16le(bytes, 20) };
  }
  if (header_size < 40 || bytes.length < 26) return null;
  // A negative height draws the rows top-down.
  return { type: "image/bmp", width: i32le(bytes, 18), height: Math.abs(i32le(bytes, 22)) };
}

function svg_length(value: string | undefined): number | null {
  const match = value === undefined ? null : SVG_LENGTH.exec(value);
  return match?.[1] === undefined ? null : Number(match[1]);
}

/** One attribute of the root element's start tag, with either quote. */
function svg_attribute(tag: string, name: string): string | undefined {
  const match = new RegExp(`\\s${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`).exec(tag);
  return match ? (match[1] ?? match[2]) : undefined;
}

/**
 * An SVG document whose root is `<svg>` in the SVG namespace. A document
 * type or entity declaration is refused: an image needs neither, and both
 * can expand. Its size comes from `width` and `height` in pixels, else the
 * viewBox, else the browser's 300 by 150.
 */
function svg(bytes: Uint8Array): ImageHeader | null {
  let text: string;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
  if (/<!DOCTYPE|<!ENTITY/i.test(text)) return null;
  const prolog = /^\uFEFF?\s*(?:<\?xml[^>]*\?>\s*)?(?:<!--[\s\S]*?-->\s*)*<svg[\s>]/.exec(text);
  if (!prolog) return null;
  const tag_end = text.indexOf(">", prolog[0].length - 1);
  if (tag_end < 0) return null;
  const tag = text.slice(prolog[0].length - 5, tag_end);
  if (svg_attribute(tag, "xmlns") !== SVG_NAMESPACE) return null;

  let width = svg_length(svg_attribute(tag, "width"));
  let height = svg_length(svg_attribute(tag, "height"));
  const view_box = svg_attribute(tag, "viewBox")
    ?.trim()
    .split(/[\s,]+/)
    .map(Number);
  const box =
    view_box?.length === 4 &&
    view_box.every(Number.isFinite) &&
    view_box[2]! > 0 &&
    view_box[3]! > 0
      ? { width: view_box[2]!, height: view_box[3]! }
      : null;
  if (width === null && height === null) {
    width = box?.width ?? SVG_DEFAULT_WIDTH;
    height = box?.height ?? SVG_DEFAULT_HEIGHT;
  } else if (width === null) {
    width = box && height !== null ? (height * box.width) / box.height : SVG_DEFAULT_WIDTH;
  } else if (height === null) {
    height = box ? (width * box.height) / box.width : SVG_DEFAULT_HEIGHT;
  }
  return {
    type: "image/svg+xml",
    width: Math.max(1, Math.round(width)),
    height: Math.max(1, Math.round(height ?? SVG_DEFAULT_HEIGHT)),
  };
}

/**
 * The format and pixel size of `bytes`, read from its header, whatever its
 * size; null when it is not a PNG, JPEG, GIF, WebP, BMP or SVG image or its
 * header is cut short.
 */
export function sniffImageHeader(bytes: Uint8Array): ImageHeader | null {
  return png(bytes) ?? jpeg(bytes) ?? gif(bytes) ?? webp(bytes) ?? bmp(bytes) ?? svg(bytes);
}

/** Whether a sniffed image is within the byte, side and pixel ceilings of a picture. */
export function isPictureSized(header: ImageHeader, byteLength: number): boolean {
  return (
    byteLength <= MAX_PICTURE_BYTES &&
    header.width >= 1 &&
    header.height >= 1 &&
    header.width <= MAX_PICTURE_SIDE &&
    header.height <= MAX_PICTURE_SIDE &&
    header.width * header.height <= MAX_PICTURE_PIXELS
  );
}

/**
 * The format and pixel size of `bytes`, or null when it is not an image of
 * a known format or is past a picture's ceilings.
 */
export function readImageHeader(bytes: Uint8Array): ImageHeader | null {
  if (bytes.length === 0 || bytes.length > MAX_PICTURE_BYTES) return null;
  const header = sniffImageHeader(bytes);
  return header && isPictureSized(header, bytes.length) ? header : null;
}
