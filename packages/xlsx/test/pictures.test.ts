import { beforeAll, describe, expect, it } from "bun:test";

import {
  fromXlsxWorkbook,
  initSheetwrite,
  type SheetPicture,
  toXlsxWorkbook,
  type WorkbookMedia,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { mediaId } from "@sheetwrite/core/codec";

import { xlsxAddon } from "../src/index.js";
import { packageProblems } from "./raw-opc.js";
import {
  book,
  collectWarnings,
  columns,
  editParts,
  fixture,
  partNames,
  partText,
  sheet,
  sheetAt,
  withoutSidecar,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const DRAWING = "xl/drawings/sheetwrite-drawing1.xml";

/** A PNG's signature and header chunk, which is all an import reads of it. */
function png(width: number, height: number): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(33);
  bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
  bytes.set([0x49, 0x48, 0x44, 0x52], 12);
  const view = new DataView(bytes.buffer);
  view.setUint32(16, width);
  view.setUint32(20, height);
  return bytes;
}

function jpeg(width: number, height: number): Uint8Array<ArrayBuffer> {
  // SOI, then SOF0 with the size.
  return new Uint8Array([
    0xff,
    0xd8,
    0xff,
    0xc0,
    0x00,
    0x0b,
    0x08,
    height >> 8,
    height & 0xff,
    width >> 8,
    width & 0xff,
    0x01,
    0x01,
    0x11,
    0x00,
  ]);
}

const SVG = new TextEncoder().encode(
  '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>',
);

async function media(
  bytes: Uint8Array<ArrayBuffer>,
  type: WorkbookMedia["type"],
  width: number,
  height: number,
  fallback?: Uint8Array,
): Promise<WorkbookMedia> {
  return {
    id: await mediaId(bytes),
    type,
    data: bytes.toBase64(),
    width,
    height,
    ...(fallback ? { fallback: fallback.toBase64() } : {}),
  };
}

/** A sheet with one picture of each mode, a PNG, a JPEG and an SVG with its PNG. */
async function authored(): Promise<WorkbookSnapshot> {
  const images = [
    await media(png(120, 60), "image/png", 120, 60),
    await media(jpeg(30, 20), "image/jpeg", 30, 20),
    await media(SVG, "image/svg+xml", 40, 20, png(80, 40)),
  ];
  const [photo, logo, icon] = images.map((entry) => entry.id);
  const pictures: SheetPicture[] = [
    {
      id: "p1",
      media: photo!,
      name: "Picture 1",
      altText: "Sales by region,\nfirst quarter",
      anchor: {
        kind: "twoCell",
        from: { row: 1, col: 1, offsetX: 4, offsetY: 2 },
        to: { row: 4, col: 3, offsetX: 10, offsetY: 6 },
      },
    },
    {
      id: "p2",
      media: logo!,
      name: "Logo",
      decorative: true,
      lockAspectRatio: false,
      anchor: {
        kind: "oneCell",
        from: { row: 6, col: 0, offsetX: 0, offsetY: 0 },
        width: 30,
        height: 20,
      },
    },
    {
      id: "p3",
      media: icon!,
      name: "Icon",
      altText: "Warning",
      anchor: { kind: "absolute", x: 200, y: 40, width: 40, height: 20 },
    },
  ];
  return book([sheet("s1", "Report", [], { rowCount: 20, columns: columns(6), pictures })], {
    media: images,
  });
}

/** Pictures as an import gives them: everything but the ID, which the file does not keep. */
function without_ids(pictures: readonly SheetPicture[] | undefined) {
  return (pictures ?? []).map(({ id: _id, ...picture }) => picture);
}

describe("pictures in XLSX", () => {
  it("writes each image once under xl/media, with Excel's pictures, and reads them back", async () => {
    const snapshot = await authored();
    const bytes = await toXlsxWorkbook(snapshot);

    expect(packageProblems(bytes)).toEqual([]);
    expect(
      partNames(bytes)
        .filter((name) => name.startsWith("xl/media/"))
        .sort(),
    ).toEqual([
      "xl/media/sheetwrite-image1.png",
      "xl/media/sheetwrite-image2.jpeg",
      "xl/media/sheetwrite-image3.png",
      "xl/media/sheetwrite-image4.svg",
    ]);
    const drawing = partText(bytes, DRAWING);
    expect(drawing).toContain('<xdr:twoCellAnchor editAs="twoCell"');
    expect(drawing).toContain("<xdr:oneCellAnchor");
    expect(drawing).toContain("<xdr:absoluteAnchor");
    expect(drawing).toContain('descr="Sales by region,&#10;first quarter"');
    expect(drawing).toContain("<adec:decorative");
    expect(drawing).toContain("<asvg:svgBlip");

    // As another application saves it: only Excel's own parts hold the pictures.
    const restored = await fromXlsxWorkbook(withoutSidecar(bytes));
    const original = sheetAt(snapshot).pictures;
    expect(without_ids(sheetAt(restored).pictures)).toEqual(without_ids(original));
    expect(restored.workbook.media).toEqual(snapshot.workbook.media);
  });

  it("opens a picture another application saved as an editable picture, and saves it as Excel's", async () => {
    const opened = await fromXlsxWorkbook(await fixture("preserve-picture.xlsx"));

    expect(sheetAt(opened).pictures).toEqual([
      expect.objectContaining({
        name: "Graphics 1",
        altText: "Graphics 1",
        lockAspectRatio: false,
        anchor: expect.objectContaining({
          kind: "twoCell",
          from: expect.objectContaining({ row: 0, col: 2 }),
        }),
      }),
    ]);
    expect(opened.workbook.media?.map((entry) => entry.type)).toEqual(["image/jpeg"]);
    // The picture is Sheetwrite's now, so no part of it is kept as the file's own.
    expect(
      opened.workbook.xlsxSource?.parts.some((part) => part.name.startsWith("xl/media/")),
    ).not.toBe(true);
    const saved = await toXlsxWorkbook(opened);
    expect(packageProblems(saved)).toEqual([]);
    expect(partNames(saved)).toContain("xl/media/sheetwrite-image1.jpeg");
  });

  it("keeps images out of the Sheetwrite metadata sheet", async () => {
    const snapshot = await authored();
    const bytes = await toXlsxWorkbook(snapshot);
    const metadata = partNames(bytes)
      .filter((name) => name.startsWith("xl/worksheets/sheet"))
      .map((name) => partText(bytes, name))
      .find((text) => text.includes("sheetwrite-workbook-metadata-v1"));

    expect(metadata).toBeDefined();
    expect(metadata).not.toContain(snapshot.workbook.media?.[0]?.data);
  });

  it("reads Excel's inserted picture, a two-cell anchor that moves but does not size", async () => {
    const bytes = editParts(await toXlsxWorkbook(await authored()), {
      [DRAWING]: (xml) => xml.replace('editAs="twoCell"', 'editAs="oneCell"'),
    });

    const restored = await fromXlsxWorkbook(withoutSidecar(bytes));

    // Columns B and C are 80 pixels wide and rows 2 to 4 are 20 high.
    expect(sheetAt(restored).pictures?.[0]?.anchor).toEqual({
      kind: "oneCell",
      from: { row: 1, col: 1, offsetX: 4, offsetY: 2 },
      width: 80 + 80 + 10 - 4,
      height: 20 * 3 + 6 - 2,
    });
  });

  it("keeps a picture whose image is not one, and a cropped one, as the file had them", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const bytes = editParts(await toXlsxWorkbook(await authored()), {
      // A web page named as the JPEG.
      "xl/media/sheetwrite-image2.jpeg": "<html><script>alert(1)</script></html>",
      // The first picture now shows only part of its image.
      [DRAWING]: (xml) => xml.replace("<a:stretch>", '<a:srcRect l="10000"/><a:stretch>'),
    });

    const restored = await fromXlsxWorkbook(withoutSidecar(bytes), { onWarning: on_warning });

    expect(sheetAt(restored).pictures?.map((picture) => picture.name)).toEqual(["Icon"]);
    expect(restored.workbook.media?.map((entry) => entry.type)).toEqual(["image/svg+xml"]);
    expect(warnings.some((warning) => warning.message.includes("picture"))).toBe(true);
    // Both kept pictures still show in the file Sheetwrite writes again.
    const again = await toXlsxWorkbook(restored);
    expect(packageProblems(again)).toEqual([]);
    const kept = partNames(again).filter((name) => name.startsWith("xl/media/"));
    expect(kept).toContain("xl/media/sheetwrite-image1.png");
    expect(kept).toContain("xl/media/sheetwrite-image2.jpeg");
  });

  it("writes a WebP picture as its PNG, which Excel draws, and leaves out one without a PNG", async () => {
    // RIFF, WEBP and a VP8X header: a 20 by 20 image, as far as a header reader looks.
    const webp = new Uint8Array(30);
    webp.set(new TextEncoder().encode("RIFF"));
    webp.set(new TextEncoder().encode("WEBPVP8X"), 8);
    webp.set([19, 0, 0, 19, 0, 0], 24);
    const drawn = await media(webp, "image/webp", 20, 20, png(20, 20));
    const bare = await media(webp, "image/webp", 20, 20);
    const anchor = {
      kind: "oneCell" as const,
      from: { row: 0, col: 0, offsetX: 0, offsetY: 0 },
      width: 20,
      height: 20,
    };
    const snapshot = book(
      [
        sheet("s1", "Report", [], {
          rowCount: 5,
          columns: columns(3),
          pictures: [{ id: "p1", media: drawn.id, name: "Purple", anchor }],
        }),
        // A second picture of the same image shares its one PNG.
        sheet("s2", "Copy", [], {
          rowCount: 5,
          columns: columns(3),
          pictures: [{ id: "p2", media: drawn.id, name: "Twin", anchor }],
        }),
      ],
      { media: [drawn] },
    );
    const { warnings, onWarning: on_warning } = collectWarnings();

    const bytes = await toXlsxWorkbook(snapshot, { onWarning: on_warning });
    const without_png = await toXlsxWorkbook(
      book(
        [
          sheet("s1", "Report", [], {
            rowCount: 5,
            columns: columns(3),
            pictures: [{ id: "p1", media: bare.id, anchor }],
          }),
        ],
        {
          media: [bare],
        },
      ),
      { onWarning: on_warning },
    );

    expect(partNames(bytes).filter((name) => name.startsWith("xl/media/"))).toEqual([
      "xl/media/sheetwrite-image1.png",
    ]);
    const restored = await fromXlsxWorkbook(withoutSidecar(bytes));
    expect(restored.workbook.media?.map((entry) => entry.type)).toEqual(["image/png"]);
    expect(sheetAt(restored).pictures?.[0]?.name).toBe("Purple");
    expect(partNames(without_png).some((name) => name.startsWith("xl/media/"))).toBe(false);
    expect(warnings.map((warning) => warning.message)).toEqual([
      "A WebP picture without its PNG rendition is not written; Excel needs the PNG",
    ]);
  });
});
