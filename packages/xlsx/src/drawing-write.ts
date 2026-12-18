import { DRAWING_CONTENT, SPREADSHEET_DRAWING_NS } from "./chart-xml.js";
import { type ContentTypeOverride, relationshipsPart, relationshipsXml } from "./opc.js";
import type { XlsxCodecContext } from "./resources.js";
import { XmlBuffer } from "./xml.js";
import type { ZipPart } from "./zip.js";

/** A part a drawing object refers to: its relationship type and absolute target. */
interface DrawingTarget {
  readonly type: string;
  readonly target: string;
}

/** One object to place in a worksheet drawing: a picture, a chart, or a slicer or timeline shape. */
export interface DrawingObject {
  /** The parts the anchor refers to; a slicer shape names its view, not a part, and has none. */
  readonly targets: readonly DrawingTarget[];
  /**
   * A self-contained anchor element, with its own namespace declarations.
   * `relationshipIds` name `targets`, in their order.
   */
  anchorXml(objectId: number, relationshipIds: readonly string[]): string;
}

/** `${stem}.xml`, or `${stem}-2.xml` and so on when a kept part already has the name. */
export function freePartName(stem: string, used: ReadonlySet<string>): string {
  let name = `${stem}.xml`;
  for (let suffix = 2; used.has(name.toLowerCase()); suffix++) name = `${stem}-${suffix}.xml`;
  return name;
}

/** A new worksheet drawing that holds only Sheetwrite's pictures, charts and slicer shapes. */
export function drawingParts(
  part: string,
  objects: readonly DrawingObject[],
  context: XlsxCodecContext,
): { parts: ZipPart[]; override: ContentTypeOverride } {
  const xml = new XmlBuffer(context);
  xml.append(
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="${SPREADSHEET_DRAWING_NS}">`,
  );
  const relationships: { id: string; type: string; target: string }[] = [];
  for (const [index, object] of objects.entries()) {
    const ids = object.targets.map(({ type, target }) => {
      const id = `rId${relationships.length + 1}`;
      relationships.push({ id, type, target });
      return id;
    });
    xml.append(object.anchorXml(index + 1, ids));
  }
  xml.append("</xdr:wsDr>");

  return {
    parts: [
      { name: part, data: xml.finish() },
      { name: relationshipsPart(part), data: relationshipsXml(relationships, context) },
    ],
    override: { part, contentType: DRAWING_CONTENT },
  };
}
