import { parseCellReference } from "./cell-reference.js";
import { MAIN_NAMESPACES } from "./format.js";
import { OpcPackage, type OpcRelationship, relationshipTypeMatches } from "./opc.js";
import { readerFailure, displayText } from "./reader-values.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import { assertXmlRoot, xmlAttribute, xmlChild, xmlChildren } from "./xml.js";

/** One shape's `<x:ClientData>`, whatever prefix binds Excel's VML namespace. */
const CLIENT_DATA = /<(?:[\w.-]+:)?ClientData\b([^>]*)>([\s\S]*?)<\/(?:[\w.-]+:)?ClientData\s*>/g;
const NOTE_OBJECT = /\bObjectType\s*=\s*["']Note["']/;
const ROW = /<(?:[\w.-]+:)?Row\s*>\s*(\d+)\s*</;
const COLUMN = /<(?:[\w.-]+:)?Column\s*>\s*(\d+)\s*</;
/** `<x:Visible/>`, or `<x:Visible>` holding nothing or a true value. */
const VISIBLE = /<(?:[\w.-]+:)?Visible\s*(?:\/>|>\s*(?:t|true|1)?\s*<)/i;

/**
 * The cells, as `row:col`, whose notes are saved as shown: Excel marks a
 * shown note with `<x:Visible/>` in its VML shape's client data. Only these
 * four elements matter, so the drawing is scanned rather than parsed as XML:
 * VML is legacy markup, and a drawing another writer did not keep
 * well-formed must not fail the import over a display flag.
 */
function shown_note_cells(
  package_file: OpcPackage,
  relationships: readonly OpcRelationship[],
): Set<string> {
  const shown = new Set<string>();
  const decoder = new TextDecoder();
  for (const relationship of relationships) {
    if (relationship.external || !relationshipTypeMatches(relationship.type, "vmlDrawing")) {
      continue;
    }

    const vml = decoder.decode(package_file.read(relationship.target));
    for (const [, attributes = "", body = ""] of vml.matchAll(CLIENT_DATA)) {
      if (!NOTE_OBJECT.test(attributes) || !VISIBLE.test(body)) continue;
      const row = ROW.exec(body)?.[1];
      const col = COLUMN.exec(body)?.[1];
      if (row !== undefined && col !== undefined) shown.add(`${row}:${col}`);
    }
  }
  return shown;
}

export function parseComments(
  packageFile: OpcPackage,
  sheetPart: string,
  relationships: readonly OpcRelationship[],
  context: XlsxCodecContext,
): { comments: { row: number; col: number; text: string; visible: boolean }[]; present: boolean } {
  const relationship = relationships.find(
    (candidate) => relationshipTypeMatches(candidate.type, "comments") && !candidate.external,
  );
  if (!relationship) return { comments: [], present: false };
  const root = packageFile.readXml(relationship.target);
  assertXmlRoot(root, "comments", MAIN_NAMESPACES, relationship.target);
  const list = xmlChild(root, "commentList");
  if (!list) return { comments: [], present: true };
  const shown = shown_note_cells(packageFile, relationships);
  const comments = xmlChildren(list, "comment").map((comment) => {
    const reference = xmlAttribute(comment, "ref");
    if (!reference) return readerFailure(`comment in ${sheetPart} has no cell reference`);
    const address =
      parseCellReference(reference) ?? readerFailure(`cell reference ${reference} is invalid`);
    const text = xmlChild(comment, "text") ?? comment;
    if (xmlChildren(text, "r").length > 0) {
      emitWarning(context, {
        code: "rich-text",
        message: "Comment rich text formatting was flattened",
        part: relationship.target,
        cell: reference,
      });
    }
    return {
      ...address,
      text: displayText(text),
      visible: shown.has(`${address.row}:${address.col}`),
    };
  });
  return { comments, present: true };
}
