import type {
  ChartDefinition,
  SheetPicture,
  SheetSnapshot,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import { MAX_CHARTS_PER_SHEET } from "@sheetwrite/core/codec";

import type { readChartFrame } from "./chart-read.js";
import { elementXml } from "./chart-xml.js";
import {
  type OpcPackage,
  type OpcRelationship,
  relationshipsPart,
  relationshipsXml,
  relationshipTypeMatches,
} from "./opc.js";
import { isPictureAnchor, type PictureReadState, readPicture } from "./picture-read.js";
import type { ChartedPivot } from "./pivot-chart-source.js";
import { checkAbort, emitWarning, type XlsxCodecContext } from "./resources.js";
import { parseXml, type XmlElement, xmlAttribute, xmlLocalName } from "./xml.js";

export interface DrawingReadResult {
  /** Chart, image and drawing parts owned by `Sheet.charts` and `Sheet.pictures`, so preservation skips them. */
  readonly modelled: ReadonlySet<string>;
  /** Drawing parts reduced to the anchors of charts and pictures the model cannot hold. */
  readonly replacements: ReadonlyMap<string, Uint8Array>;
}

/** The module that reads chart parts, which loads only for workbooks with charts. */
export interface ChartReader {
  readonly readChartFrame: typeof readChartFrame;
}

export interface DrawingReadInput {
  readonly snapshot: WorkbookSnapshot;
  readonly sheetParts: readonly string[];
  readonly metadata: WorkbookSnapshot | undefined;
  readonly extendSheet: (sheet: SheetSnapshot, row: number, col: number) => void;
  /** The imported pivots, which PivotCharts name. */
  readonly pivots: readonly ChartedPivot[];
  /** The chart reader, already loading when the package declares a chart part. */
  readonly chartReader: Promise<ChartReader> | undefined;
}

export interface DrawingReader {
  readonly packageFile: OpcPackage;
  readonly input: DrawingReadInput;
  readonly context: XlsxCodecContext;
  /** Receives every chart and image part that became a Sheetwrite chart or picture. */
  readonly modelled: Set<string>;
  /** The images the pictures read so far show. */
  readonly pictures: PictureReadState;
}

interface DrawingRead {
  readonly charts: ChartDefinition[];
  readonly pictures: SheetPicture[];
  readonly retained: XmlElement[];
  readonly root: XmlElement;
  readonly relationships: readonly OpcRelationship[];
}

/** The relationship id of the first `c:chart` below `element` that has one; a chart's own children are not searched. */
function chart_id(element: XmlElement): string | undefined {
  for (const node of element.children) {
    const id = xmlLocalName(node.name) === "chart" ? xmlAttribute(node, "id") : chart_id(node);
    if (id !== undefined) return id;
  }
  return undefined;
}

/** The chart part the graphic frame `anchor` shows, through its `c:chart` element. */
function chart_relationship(
  anchor: XmlElement,
  relationships: readonly OpcRelationship[],
): OpcRelationship | undefined {
  const id = chart_id(anchor);
  return relationships.find(
    (entry) => entry.id === id && !entry.external && relationshipTypeMatches(entry.type, "chart"),
  );
}

async function read_drawing(
  reader: DrawingReader,
  drawing_part: string,
  sheet: SheetSnapshot,
  sheet_number: number,
): Promise<DrawingRead> {
  const { packageFile: package_file, input, context, modelled, pictures: state } = reader;
  const relationships = package_file.relationships(drawing_part);
  const root = parseXml(await package_file.readBytes(drawing_part), drawing_part, context);
  const charts: ChartDefinition[] = [...(sheet.charts ?? [])];
  const pictures: SheetPicture[] = [...(sheet.pictures ?? [])];
  let kept_picture = false;
  const retained: XmlElement[] = [];
  const read_targets = new Set<string>();
  const retained_targets = new Set<string>();
  // Sheetwrite names each chart frame with its chart ID, so the sidecar matches by name.
  const sidecar = new Map(
    (input.metadata?.sheets.find((entry) => entry.id === sheet.id)?.charts ?? []).map((chart) => [
      chart.id,
      chart,
    ]),
  );

  for (const anchor_node of root.children) {
    checkAbort(context);
    if (isPictureAnchor(anchor_node)) {
      const read = await readPicture(
        package_file,
        relationships,
        anchor_node,
        sheet,
        sheet_number,
        pictures.length,
        state,
        input.extendSheet,
      );
      if (read) {
        pictures.push(read.picture);
        for (const target of read.targets) modelled.add(target);
      } else {
        retained.push(anchor_node);
        kept_picture = true;
      }
      continue;
    }
    const relationship = chart_relationship(anchor_node, relationships);
    let chart: ChartDefinition | undefined;
    const has_room = charts.length < MAX_CHARTS_PER_SHEET;
    if (relationship && !read_targets.has(relationship.target) && has_room) {
      read_targets.add(relationship.target);
      // A chart part without its content type still reads as a chart.
      const { readChartFrame: read_chart_frame } = await (input.chartReader ??
        import("./chart-read.js"));
      chart = await read_chart_frame(reader, {
        anchor: anchor_node,
        part: relationship.target,
        sheet,
        sheetNumber: sheet_number,
        charts,
        authored: sidecar,
      });
    }
    if (!chart || !relationship) {
      retained.push(anchor_node);
      // One warning per chart part: repeated frames must not flood the host.
      if (relationship && !retained_targets.has(relationship.target)) {
        retained_targets.add(relationship.target);
        emitWarning(context, {
          code: "unsupported-feature",
          message:
            "Chart has no Sheetwrite chart equivalent, so it is not editable; opaque-part preservation keeps its original parts",
          part: relationship.target,
          sheet: sheet.name,
        });
      }
      continue;
    }

    // One authored chart maps to one frame, so a copied frame name gets a new ID.
    sidecar.delete(chart.id);
    charts.push(chart);
    modelled.add(relationship.target);
  }
  if (kept_picture) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "A linked, cropped, turned or grouped picture, or one in a format Sheetwrite does not show, is not editable; opaque-part preservation keeps its original parts",
      part: drawing_part,
      sheet: sheet.name,
    });
  }
  // A kept anchor still points at its parts, even when another anchor that
  // shows the same part became editable: a repeated chart frame, a cropped
  // copy of a picture. Keep those parts and relationships.
  const kept_ids = new Set<string>();
  for (const anchor of retained) referenced_ids(anchor, kept_ids);
  for (const entry of relationships) {
    if (kept_ids.has(entry.id)) modelled.delete(entry.target);
  }
  return { charts, pictures, retained, root, relationships };
}

/** The relationship ids an element and its children name, in `r:id`, `r:embed` and `r:link`. */
function referenced_ids(element: XmlElement, ids: Set<string>): void {
  for (const name in element.attributes) {
    const local = xmlLocalName(name);
    if (name.includes(":") && (local === "id" || local === "embed" || local === "link")) {
      const value = element.attributes[name];
      if (value !== undefined) ids.add(value);
    }
  }
  for (const child of element.children) referenced_ids(child, ids);
}

/**
 * Map native chart parts to `Sheet.charts`, and pictures to `Sheet.pictures`
 * with their images in `Workbook.media`. Only sheets with a drawing that
 * points at a chart or an image parse any drawing XML, so workbooks without
 * them pay one relationship scan per sheet.
 */
export async function readDrawings(
  packageFile: OpcPackage,
  input: DrawingReadInput,
  context: XlsxCodecContext,
): Promise<DrawingReadResult> {
  const reader: DrawingReader = {
    packageFile,
    input,
    context,
    modelled: new Set(),
    pictures: { media: new Map() },
  };
  const { modelled } = reader;
  const replacements = new Map<string, Uint8Array>();

  for (const [index, sheet] of input.snapshot.sheets.entries()) {
    const sheet_part = input.sheetParts[index];
    if (sheet_part === undefined) continue;

    const drawings = packageFile
      .relationships(sheet_part)
      .filter((entry) => !entry.external && relationshipTypeMatches(entry.type, "drawing"));
    // A dashboard's charts come from metadata; the export writes its drawing again.
    if (sheet.kind === "dashboard") {
      for (const drawing of drawings) {
        modelled.add(drawing.target);
        for (const entry of packageFile.relationships(drawing.target)) {
          if (!entry.external) modelled.add(entry.target);
        }
      }
      continue;
    }
    for (const drawing of drawings) {
      if (
        !packageFile
          .relationships(drawing.target)
          .some(
            (entry) =>
              relationshipTypeMatches(entry.type, "chart") ||
              relationshipTypeMatches(entry.type, "image"),
          )
      )
        continue;

      const read = await read_drawing(reader, drawing.target, sheet, index + 1);
      // Earlier drawings may already fill the sheet's charts and pictures;
      // untouched drawings keep their bytes.
      if (
        read.charts.length === (sheet.charts?.length ?? 0) &&
        read.pictures.length === (sheet.pictures?.length ?? 0)
      ) {
        continue;
      }
      if (read.charts.length > 0) sheet.charts = read.charts;
      if (read.pictures.length > 0) sheet.pictures = read.pictures;
      if (read.retained.length === 0) {
        modelled.add(drawing.target);
        continue;
      }

      // Kept anchors still need their own drawing; the modelled charts leave it.
      replacements.set(
        drawing.target,
        new TextEncoder().encode(elementXml({ ...read.root, children: read.retained })),
      );
      const kept = read.relationships
        .filter((entry) => !modelled.has(entry.target))
        .map((entry) => ({ ...entry, target: entry.external ? entry.target : `/${entry.target}` }));
      replacements.set(relationshipsPart(drawing.target), relationshipsXml(kept, context));
    }
  }
  const { media } = reader.pictures;
  if (media.size > 0) input.snapshot.workbook.media = [...media.values()];
  return { modelled, replacements };
}
