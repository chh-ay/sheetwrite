import type {
  PictureAnchor,
  PictureCell,
  SheetPicture,
  SheetSnapshot,
  WorkbookMedia,
  WorkbookSnapshot,
} from "@sheetwrite/core";

import { EMU_PER_PIXEL, SPREADSHEET_DRAWING_NS } from "./chart-xml.js";
import type { DrawingObject } from "./drawing-write.js";
import { DRAWINGML_NS, RELATIONSHIPS_NS } from "./format.js";
import type { ContentTypeOverride } from "./opc.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import { escapeXml } from "./xml.js";
import type { ZipPart } from "./zip.js";

const IMAGE_REL = `${RELATIONSHIPS_NS}/image`;
/** Office's extension that names a picture's SVG beside the PNG every reader shows. */
export const SVG_BLIP_URI = "{96DAC541-7B7A-43D3-8B79-37D633B846F1}";
const SVG_NS = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
/** Office's extension that marks a picture as decorative for screen readers. */
export const DECORATIVE_URI = "{C183D7F6-B498-43B3-948B-1728B52AA6E4}";
const DECORATIVE_NS = "http://schemas.microsoft.com/office/drawing/2017/decorative";

/** The file extension of each picture format's media part. */
const EXTENSIONS: Readonly<Record<WorkbookMedia["type"], string>> = {
  "image/png": "png",
  "image/jpeg": "jpeg",
  "image/gif": "gif",
  "image/webp": "webp",
  "image/svg+xml": "svg",
};

/** The media parts of one image: the part Excel shows, and an SVG's own part beside it. */
interface MediaParts {
  readonly shown: string;
  readonly svg?: string;
}

const emu = (pixels: number): number => Math.round(pixels * EMU_PER_PIXEL);

function cell_xml(tag: "from" | "to", cell: PictureCell): string {
  return `<xdr:${tag}><xdr:col>${cell.col}</xdr:col><xdr:colOff>${emu(cell.offsetX)}</xdr:colOff><xdr:row>${cell.row}</xdr:row><xdr:rowOff>${emu(cell.offsetY)}</xdr:rowOff></xdr:${tag}>`;
}

/** An attribute value; line breaks stay line breaks, where a reader would turn them into spaces. */
function attribute(value: string): string {
  return escapeXml(value).replace(/[\t\n\r]/gu, (character) => `&#${character.charCodeAt(0)};`);
}

/**
 * The `xdr:pic` of a picture, as Excel writes an inserted one: its name and
 * alt text on `cNvPr`, the decorative mark in its extension list, the locked
 * proportions, and the image, with an SVG's own part named beside its PNG.
 */
function picture_xml(picture: SheetPicture, object_id: number, ids: readonly string[]): string {
  const [shown = "", svg] = ids;
  const name = picture.name ?? `Picture ${object_id}`;
  const description = picture.altText ? ` descr="${attribute(picture.altText)}"` : "";
  const decorative = picture.decorative
    ? `<a:extLst><a:ext uri="${DECORATIVE_URI}"><adec:decorative xmlns:adec="${DECORATIVE_NS}" val="1"/></a:ext></a:extLst>`
    : "";
  const locks = picture.lockAspectRatio === false ? "" : '<a:picLocks noChangeAspect="1"/>';
  const svg_blip =
    svg === undefined
      ? ""
      : `<a:extLst><a:ext uri="${SVG_BLIP_URI}"><asvg:svgBlip xmlns:asvg="${SVG_NS}" r:embed="${escapeXml(svg)}"/></a:ext></a:extLst>`;
  return (
    `<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="${object_id}" name="${attribute(name)}"${description}>${decorative}</xdr:cNvPr>` +
    `<xdr:cNvPicPr>${locks}</xdr:cNvPicPr></xdr:nvPicPr>` +
    `<xdr:blipFill><a:blip r:embed="${escapeXml(shown)}">${svg_blip}</a:blip><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>` +
    `<xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>`
  );
}

/**
 * The anchor of a picture, in its mode: Excel's "Move and size with cells"
 * is a two-cell anchor, "Move but don't size with cells" a one-cell anchor,
 * and "Don't move or size with cells" an absolute one.
 */
function anchor_xml(anchor: PictureAnchor, pic: string): string {
  const namespaces = `xmlns:xdr="${SPREADSHEET_DRAWING_NS}" xmlns:a="${DRAWINGML_NS}" xmlns:r="${RELATIONSHIPS_NS}"`;
  if (anchor.kind === "twoCell") {
    return `<xdr:twoCellAnchor editAs="twoCell" ${namespaces}>${cell_xml("from", anchor.from)}${cell_xml("to", anchor.to)}${pic}<xdr:clientData/></xdr:twoCellAnchor>`;
  }
  const extent = `<xdr:ext cx="${emu(anchor.width)}" cy="${emu(anchor.height)}"/>`;
  if (anchor.kind === "oneCell") {
    return `<xdr:oneCellAnchor ${namespaces}>${cell_xml("from", anchor.from)}${extent}${pic}<xdr:clientData/></xdr:oneCellAnchor>`;
  }
  return `<xdr:absoluteAnchor ${namespaces}><xdr:pos x="${emu(anchor.x)}" y="${emu(anchor.y)}"/>${extent}${pic}<xdr:clientData/></xdr:absoluteAnchor>`;
}

/**
 * The pictures of a workbook as Excel's parts: each image once under
 * `xl/media`, however many pictures show it, and each picture as an anchor
 * for its sheet's drawing. An SVG is written with its PNG fallback, which
 * Excel shows and needs in every file, and a WebP as its PNG fallback alone,
 * as Excel draws no WebP; one without a fallback is left out with a warning.
 */
export class PictureParts {
  readonly parts: ZipPart[] = [];
  readonly overrides: ContentTypeOverride[] = [];
  readonly #media: ReadonlyMap<string, WorkbookMedia>;
  readonly #written = new Map<string, MediaParts>();
  /** The kept parts' names, lower-cased; a kept picture may still show `sheetwrite-image1.png`. */
  readonly #kept: ReadonlySet<string>;
  readonly #context: XlsxCodecContext;
  #next = 1;

  constructor(snapshot: WorkbookSnapshot, kept: ReadonlySet<string>, context: XlsxCodecContext) {
    this.#media = new Map((snapshot.workbook.media ?? []).map((entry) => [entry.id, entry]));
    this.#kept = kept;
    this.#context = context;
  }

  /** The drawing objects of `sheet`'s pictures, in drawing order. */
  sheet(sheet: SheetSnapshot): DrawingObject[] {
    const objects: DrawingObject[] = [];
    for (const picture of sheet.pictures ?? []) {
      const parts = this.#parts_of(picture.media, sheet);
      if (!parts) continue;
      objects.push({
        targets: [
          { type: IMAGE_REL, target: `/${parts.shown}` },
          ...(parts.svg === undefined ? [] : [{ type: IMAGE_REL, target: `/${parts.svg}` }]),
        ],
        anchorXml: (object_id, ids) =>
          anchor_xml(picture.anchor, picture_xml(picture, object_id, ids)),
      });
    }
    return objects;
  }

  #parts_of(id: string, sheet: SheetSnapshot): MediaParts | undefined {
    const written = this.#written.get(id);
    if (written) return written;
    const media = this.#media.get(id);
    if (!media) return undefined;
    // Excel shows neither SVG nor WebP: it draws an SVG's PNG and has no WebP.
    const shown_by_excel = media.type !== "image/svg+xml" && media.type !== "image/webp";
    if (!shown_by_excel && media.fallback === undefined) {
      emitWarning(this.#context, {
        code: "unsupported-feature",
        message: `A ${media.type === "image/webp" ? "WebP" : "SVG"} picture without its PNG rendition is not written; Excel needs the PNG`,
        sheet: sheet.name,
      });
      return undefined;
    }
    let parts: MediaParts;
    if (media.fallback === undefined) parts = { shown: this.#add(media.data, media.type) };
    else if (media.type === "image/svg+xml") {
      parts = {
        shown: this.#add(media.fallback, "image/png"),
        svg: this.#add(media.data, media.type),
      };
    } else parts = { shown: this.#add(media.fallback, "image/png") };
    this.#written.set(id, parts);
    return parts;
  }

  #add(data: string, type: WorkbookMedia["type"]): string {
    let part = "";
    do part = `xl/media/sheetwrite-image${this.#next++}.${EXTENSIONS[type]}`;
    while (this.#kept.has(part));
    this.parts.push({ name: part, data: Uint8Array.fromBase64(data) });
    this.overrides.push({ part, contentType: type });
    return part;
  }
}
