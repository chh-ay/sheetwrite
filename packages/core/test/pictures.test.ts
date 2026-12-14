import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import { SheetwriteError } from "../src/errors.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { readImageHeader } from "../src/picture-bytes.js";
import { rebasePictureAnchor, sanitizeMedia } from "../src/picture.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { SheetPicture, WorkbookMedia, WorkbookSnapshot } from "../src/types.js";
import { answerDialog, elementAdded, makeWorkbook } from "./fixtures.js";

/** A PNG's signature and header chunk, as far as the header reader looks. */
function png(width: number, height: number): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(33);
  bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
  bytes.set([0x49, 0x48, 0x44, 0x52], 12);
  const view = new DataView(bytes.buffer);
  view.setUint32(16, width);
  view.setUint32(20, height);
  return bytes;
}

function jpeg(width: number, height: number): Uint8Array {
  // SOI, an APP0 segment to skip, then SOF0 with the size.
  return new Uint8Array([
    0xff,
    0xd8,
    0xff,
    0xe0,
    0x00,
    0x04,
    0x00,
    0x00,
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

function text(source: string): Uint8Array<ArrayBuffer> {
  return new TextEncoder().encode(source);
}

/** Media for `bytes`, under an ID that only needs the right form here. */
function media(bytes: Uint8Array, type: WorkbookMedia["type"], width: number, height: number) {
  return { id: `sha256-${"a".repeat(64)}`, type, data: bytes.toBase64(), width, height };
}

describe("picture bytes", () => {
  it("reads each format and its size from the header, never from a declared type", () => {
    const gif = new Uint8Array([...text("GIF89a"), 0x40, 0x01, 0xc8, 0x00]);
    const webp = new Uint8Array(30);
    webp.set(text("RIFF"));
    webp.set(text("WEBPVP8X"), 8);
    webp.set([0x7f, 0x02, 0x00, 0xdf, 0x01, 0x00], 24);
    const bmp = new Uint8Array(26);
    bmp.set(text("BM"));
    const bmp_view = new DataView(bmp.buffer);
    bmp_view.setUint32(14, 40, true);
    bmp_view.setInt32(18, 12, true);
    bmp_view.setInt32(22, -34, true);

    expect(readImageHeader(png(640, 400))).toEqual({ type: "image/png", width: 640, height: 400 });
    expect(readImageHeader(jpeg(300, 200))).toEqual({
      type: "image/jpeg",
      width: 300,
      height: 200,
    });
    expect(readImageHeader(gif)).toEqual({ type: "image/gif", width: 320, height: 200 });
    expect(readImageHeader(webp)).toEqual({ type: "image/webp", width: 640, height: 480 });
    expect(readImageHeader(bmp)).toEqual({ type: "image/bmp", width: 12, height: 34 });
    expect(
      readImageHeader(
        text('<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 24"/>'),
      ),
    ).toEqual({ type: "image/svg+xml", width: 48, height: 24 });
  });

  it("refuses what is not a bounded image of a known format", () => {
    for (const refused of [
      text("<html><body>not an image</body></html>"),
      text('<svg xmlns="http://www.w3.org/1999/xhtml"/>'),
      text(
        '<!DOCTYPE svg [<!ENTITY x "x">]><svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>',
      ),
      png(20_000, 10),
      png(10_000, 10_000),
      png(0, 10),
      png(10, 10).subarray(0, 20),
    ]) {
      expect(readImageHeader(refused)).toBeNull();
    }
  });

  it("refuses media whose declared type or size differs from its bytes", () => {
    expect(sanitizeMedia(media(png(4, 2), "image/png", 4, 2))).not.toBeNull();
    expect(sanitizeMedia(media(jpeg(4, 2), "image/png", 4, 2))).toBeNull();
    expect(sanitizeMedia(media(png(4, 2), "image/png", 4, 3))).toBeNull();
    expect(sanitizeMedia({ ...media(png(4, 2), "image/png", 4, 2), data: "%%%" })).toBeNull();
    expect(sanitizeMedia({ ...media(png(4, 2), "image/png", 4, 2), id: "picture" })).toBeNull();
  });

  it("keeps an SVG's or a WebP's PNG rendition, and refuses one that is not a PNG or on another format", () => {
    const svg = media(
      text('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"/>'),
      "image/svg+xml",
      8,
      4,
    );
    const fallback = png(16, 8).toBase64();

    expect(sanitizeMedia({ ...svg, fallback })).toEqual({ ...svg, fallback });
    expect(sanitizeMedia({ ...svg, fallback: jpeg(16, 8).toBase64() })).toBeNull();
    expect(sanitizeMedia({ ...svg, fallback: text("<html/>").toBase64() })).toBeNull();
    expect(sanitizeMedia({ ...media(png(4, 2), "image/png", 4, 2), fallback })).toBeNull();
    const webp = new Uint8Array(30);
    webp.set(text("RIFF"));
    webp.set(text("WEBPVP8X"), 8);
    webp.set([7, 0, 0, 3, 0, 0], 24);
    expect(sanitizeMedia({ ...media(webp, "image/webp", 8, 4), fallback })).toMatchObject({
      type: "image/webp",
      fallback,
    });
  });
});

describe("picture anchors", () => {
  const from = { row: 2, col: 1, offsetX: 4, offsetY: 6 };
  const to = { row: 5, col: 3, offsetX: 8, offsetY: 10 };

  it("moves a top-left corner with its cell and keeps the size of a oneCell picture", () => {
    const anchor = { kind: "oneCell" as const, from, width: 120, height: 80 };
    expect(
      rebasePictureAnchor(anchor, { kind: "insert", sheet: "s1", axis: "row", at: 0, count: 3 }),
    ).toEqual({ ...anchor, from: { ...from, row: 5 } });
  });

  it("stretches a twoCell picture over rows inserted under it and shrinks it when they go", () => {
    const anchor = { kind: "twoCell" as const, from, to };
    expect(
      rebasePictureAnchor(anchor, { kind: "insert", sheet: "s1", axis: "row", at: 4, count: 2 }),
    ).toEqual({ ...anchor, to: { ...to, row: 7 } });
    expect(
      rebasePictureAnchor(anchor, {
        kind: "delete",
        sheet: "s1",
        axis: "row",
        at: 1,
        count: 10,
        remaining: 40,
      }),
    ).toEqual({
      kind: "twoCell",
      from: { ...from, row: 1, offsetY: 0 },
      to: { ...to, row: 1, offsetY: 0 },
    });
  });

  it("leaves an absolute picture where it is", () => {
    const anchor = { kind: "absolute" as const, x: 10, y: 20, width: 30, height: 40 };
    expect(
      rebasePictureAnchor(anchor, { kind: "insert", sheet: "s1", axis: "column", at: 0, count: 5 }),
    ).toBe(anchor);
  });
});

let restore_stubs: () => void;
const original_raf = globalThis.requestAnimationFrame;
const original_bitmap = globalThis.createImageBitmap;
const hosts: GridImpl[] = [];

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
  // A frame runs after the code that asked for it, as in a browser, which
  // code that keeps the frame's id (the grid's notices) relies on.
  let frame_id = 0;
  globalThis.requestAnimationFrame = ((callback: FrameRequestCallback): number => {
    queueMicrotask(() => callback(0));
    return ++frame_id;
  }) as typeof globalThis.requestAnimationFrame;
  // The browser decodes the image; this one accepts any bytes it is given.
  globalThis.createImageBitmap = (async () => ({
    width: 1,
    height: 1,
    close: () => {},
  })) as unknown as typeof globalThis.createImageBitmap;
});

afterEach(() => {
  for (const grid of hosts.splice(0)) grid.destroy();
  restore_stubs();
  globalThis.requestAnimationFrame = original_raf;
  globalThis.createImageBitmap = original_bitmap;
  document.body.replaceChildren();
});

function mount_grid(): { grid: GridImpl; host: HTMLElement } {
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 400, configurable: true });
  document.body.appendChild(host);
  const grid = new GridImpl(host, { workbook: makeWorkbook(50), config: { tabs: false } });
  hosts.push(grid);
  return { grid, host };
}

function picture_frame(host: HTMLElement, id: string): HTMLElement {
  const frame = host.querySelector<HTMLElement>(`.sheetwrite-object[data-picture-id="${id}"]`);
  if (!frame) throw new Error(`expected a frame for picture ${id}`);
  return frame;
}

function only_picture(grid: GridImpl): SheetPicture {
  const [picture, ...rest] = grid.getPictures();
  if (!picture || rest.length > 0) throw new Error("expected one picture");
  return picture;
}

describe("inserting pictures", () => {
  it("places an image at the active cell at its size, moving with its cell, as one undo step", async () => {
    const { grid, host } = mount_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 3, col: 1 } });

    const result = await grid.insertPicture(png(120, 60), { altText: "Sales by region" });

    expect(result.status).toBe("applied");
    const picture = only_picture(grid);
    expect(picture).toMatchObject({
      name: "Picture 1",
      altText: "Sales by region",
      anchor: {
        kind: "oneCell",
        from: { row: 3, col: 1, offsetX: 0, offsetY: 0 },
        width: 120,
        height: 60,
      },
    });
    expect(grid.getSelectedPicture()).toEqual({ sheet: "s1", id: picture.id });
    const frame = picture_frame(host, picture.id);
    expect(frame.getAttribute("role")).toBe("img");
    expect(frame.getAttribute("aria-label")).toBe("Sales by region");
    expect(frame.querySelector("img")?.getAttribute("src")).toStartWith("blob:");

    grid.undo();
    expect(grid.getPictures()).toEqual([]);
    grid.redo();
    expect(only_picture(grid).id).toBe(picture.id);
  });

  it("scales a large image down to fit the visible cells, keeping its proportions", async () => {
    const { grid } = mount_grid();

    await grid.insertPicture(png(4000, 1000));

    const anchor = only_picture(grid).anchor;
    if (anchor.kind !== "oneCell") throw new Error("expected a oneCell picture");
    expect(anchor.width).toBeLessThan(800);
    expect(anchor.width / anchor.height).toBeCloseTo(4, 1);
  });

  it("refuses bytes that are not a picture, whatever the file is called", async () => {
    const { grid } = mount_grid();
    const html = new File([text("<script>alert(1)</script>")], "photo.png", { type: "image/png" });

    const refused = await grid.insertPicture(html).catch((error: unknown) => error);

    expect(refused).toBeInstanceOf(SheetwriteError);
    expect(refused).toMatchObject({ code: "invalid-picture", context: { reason: "type" } });
    expect(grid.getPictures()).toEqual([]);
  });
});

describe("pictures in the document", () => {
  it("follows rows inserted above it, and undo of a deletion gives back its exact corners", async () => {
    const { grid } = mount_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 4, col: 1 } });
    await grid.insertPicture(png(100, 50));
    const inserted = only_picture(grid);

    grid.applyTransaction({ patches: [{ op: "addRows", sheet: "s1", at: 0, count: 2 }] });
    expect(only_picture(grid).anchor).toMatchObject({ from: { row: 6, col: 1 } });

    grid.applyTransaction({ patches: [{ op: "removeRows", sheet: "s1", at: 5, count: 3 }] });
    expect(only_picture(grid).anchor).toMatchObject({ from: { row: 5, offsetY: 0 } });
    grid.undo();
    grid.undo();
    expect(only_picture(grid)).toEqual(inserted);
  });

  it("brings back a removed picture's image on undo, after a saved copy left it out", async () => {
    const { grid } = mount_grid();
    await grid.insertPicture(png(10, 10));
    const picture = only_picture(grid);

    grid.removePicture(picture.id);
    expect(grid.exportSnapshot().workbook.media).toBeUndefined();
    grid.undo();
    expect(only_picture(grid)).toEqual(picture);
    expect(grid.exportSnapshot().workbook.media?.map((entry) => entry.id)).toEqual([picture.media]);
  });

  it("removes the selected picture with Delete, as one undo step", async () => {
    const { grid, host } = mount_grid();
    await grid.insertPicture(png(10, 10));
    const picture = only_picture(grid);

    picture_frame(host, picture.id).dispatchEvent(
      new KeyboardEvent("keydown", { key: "Delete", bubbles: true }),
    );
    expect(grid.getPictures()).toEqual([]);
    grid.undo();
    expect(grid.getPictures()).toHaveLength(1);
  });

  it("keeps a picture's proportions when a corner handle resizes it", async () => {
    const { grid, host } = mount_grid();
    await grid.insertPicture(png(200, 100));
    const handle = picture_frame(host, only_picture(grid).id).querySelector<HTMLElement>(
      '[data-handle="se"]',
    );
    if (!handle) throw new Error("expected the se handle");

    const start = { clientX: 100, clientY: 100, pointerId: 1, bubbles: true };
    handle.dispatchEvent(new PointerEvent("pointerdown", { ...start, button: 0 }));
    document.dispatchEvent(
      new PointerEvent("pointermove", { ...start, clientX: 140, clientY: 104 }),
    );
    document.dispatchEvent(new PointerEvent("pointerup", { ...start, clientX: 140, clientY: 104 }));

    expect(only_picture(grid).anchor).toMatchObject({ width: 240, height: 120 });
  });

  it("refuses a snapshot whose picture shows an image the workbook does not hold", () => {
    const snapshot: WorkbookSnapshot = {
      schemaVersion: 1,
      workbook: { activeSheet: "s1" },
      sheets: [
        {
          id: "s1",
          name: "Sheet 1",
          order: 0,
          rowCount: 10,
          columns: [{ key: "a", header: "A", width: 80, type: "text" }],
          pictures: [
            {
              id: "p1",
              media: `sha256-${"b".repeat(64)}`,
              anchor: { kind: "absolute", x: 0, y: 0, width: 10, height: 10 },
            },
          ],
          cells: [],
        },
      ],
    };

    expect(validateWorkbookSnapshot(snapshot)).toMatchObject({
      ok: false,
      errors: [expect.objectContaining({ path: "sheets[0].pictures" })],
    });
  });
});

/** A clipboard item as Chromium's: any type, the web token format included. */
class FakeClipboardItem {
  static supports = (): boolean => true;
  readonly types: string[];

  constructor(private readonly entries: Record<string, Blob | Promise<Blob>>) {
    this.types = Object.keys(entries);
  }

  async getType(type: string): Promise<Blob> {
    const value = this.entries[type];
    if (!value) throw new Error(`Missing type ${type}`);
    return value;
  }
}

describe("pictures in and out", () => {
  const original_item = Object.getOwnPropertyDescriptor(globalThis, "ClipboardItem");
  const original_clipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  let clip: FakeClipboardItem[] = [];

  beforeEach(() => {
    clip = [];
    Object.defineProperty(globalThis, "ClipboardItem", {
      configurable: true,
      value: FakeClipboardItem,
    });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        read: async () => clip,
        write: async (items: FakeClipboardItem[]) => {
          clip = items;
        },
      },
    });
  });

  afterEach(() => {
    if (original_item) Object.defineProperty(globalThis, "ClipboardItem", original_item);
    else Reflect.deleteProperty(globalThis, "ClipboardItem");
    if (original_clipboard) Object.defineProperty(navigator, "clipboard", original_clipboard);
    else Reflect.deleteProperty(navigator, "clipboard");
  });

  /** Resolves when the grid has selected `count` pictures, as each insert selects its own. */
  function selected(grid: GridImpl, count: number): Promise<void> {
    const { promise, resolve } = Promise.withResolvers<void>();
    let seen = 0;
    const stop = grid.on("picture-select", (picture) => {
      if (picture === null || ++seen < count) return;
      stop();
      resolve();
    });
    return promise;
  }

  function message(host: HTMLElement): string {
    return host.querySelector(".sheetwrite-notice-message")?.textContent ?? "";
  }

  it("pastes a copied image, such as a screenshot, as a picture at the active cell", async () => {
    const { grid } = mount_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 5, col: 2 } });
    clip = [
      new FakeClipboardItem({
        "text/html": new Blob(['<img src="https://example.com/a.png">'], { type: "text/html" }),
        "image/png": new Blob([png(40, 30)], { type: "image/png" }),
      }),
    ];

    expect(await grid.actions.paste()).toBe("done");

    expect(only_picture(grid).anchor).toEqual({
      kind: "oneCell",
      from: { row: 5, col: 2, offsetX: 0, offsetY: 0 },
      width: 40,
      height: 30,
    });
  });

  it("pastes copied cells as cells when their image comes with them", async () => {
    const { grid } = mount_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
    clip = [
      new FakeClipboardItem({
        "text/html": new Blob(["<table><tr><td>7</td><td>8</td></tr></table>"], {
          type: "text/html",
        }),
        "text/plain": new Blob(["7\t8"], { type: "text/plain" }),
        "image/png": new Blob([png(40, 30)], { type: "image/png" }),
      }),
    ];

    await grid.actions.paste();

    expect(grid.getPictures()).toEqual([]);
    expect(grid.getCellText({ sheet: "s1", row: 0, col: 1 })).toBe("8");
  });

  it("copies a picture as PNG and pastes it again with its alt text and size", async () => {
    const { grid } = mount_grid();
    await grid.insertPicture(png(64, 32), { altText: "Logo" });
    const first = only_picture(grid);

    expect(await grid.actions.copy()).toBe("done");
    expect(clip[0]?.types).toContain("image/png");
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 10, col: 2 } });
    expect(await grid.actions.paste()).toBe("done");

    const [, second] = grid.getPictures();
    expect(second).toMatchObject({
      media: first.media,
      altText: "Logo",
      name: "Picture 2",
      anchor: { kind: "oneCell", from: { row: 10, col: 2 }, width: 64, height: 32 },
    });
    expect(second?.id).not.toBe(first.id);
    expect(grid.getSelectedPicture()?.id).toBe(second?.id);
  });

  it("cuts a picture: it goes, and pastes back as one undo step each", async () => {
    const { grid } = mount_grid();
    await grid.insertPicture(png(20, 20), { altText: "Seal" });

    expect(await grid.actions.cut()).toBe("done");
    expect(grid.getPictures()).toEqual([]);
    await grid.actions.paste();
    expect(only_picture(grid).altText).toBe("Seal");
    grid.undo();
    expect(grid.getPictures()).toEqual([]);
  });

  it("inserts the files picked with Insert › Pictures at the active cell", async () => {
    const { grid, host } = mount_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 1 } });

    const inserted = selected(grid, 2);
    grid.actions.insertPictures();
    const picker = host.querySelector<HTMLInputElement>('input[type="file"]');
    if (!picker) throw new Error("expected the file picker");
    Object.defineProperty(picker, "files", {
      configurable: true,
      value: [
        new File([png(10, 10)], "one.png", { type: "image/png" }),
        new File([new Uint8Array(jpeg(12, 8))], "two.jpg", { type: "image/jpeg" }),
      ],
    });
    picker.dispatchEvent(new Event("change"));
    await inserted;

    expect(grid.getPictures().map((picture) => picture.anchor)).toMatchObject([
      { from: { row: 2, col: 1 }, width: 10, height: 10 },
      { from: { row: 2, col: 1 }, width: 12, height: 8 },
    ]);
  });

  it("inserts dropped images where they drop, skips other files and explains a fake image", async () => {
    const { grid, host } = mount_grid();
    const scroller = host.querySelector<HTMLElement>(".sheetwrite-scroller");
    if (!scroller) throw new Error("expected the scroller");
    const files = [
      new File([text("notes")], "notes.txt", { type: "text/plain" }),
      new File([text("<html></html>")], "fake.png", { type: "image/png" }),
      new File([png(16, 16)], "dot.png", { type: "image/png" }),
    ];
    const drag = (type: string): Event => {
      const event = new Event(type, { bubbles: true, cancelable: true });
      Object.assign(event, { clientX: 200, clientY: 100 });
      Object.defineProperty(event, "dataTransfer", {
        value: { types: ["Files"], files, dropEffect: "none" },
      });
      return event;
    };
    const cell = grid.getCellAtPoint(200, 100);
    if (!cell) throw new Error("expected a cell under the drop");
    const inserted = selected(grid, 1);

    expect(scroller.dispatchEvent(drag("dragover"))).toBe(false);
    scroller.dispatchEvent(drag("drop"));
    await inserted;

    expect(only_picture(grid).anchor).toMatchObject({
      kind: "oneCell",
      from: { row: cell.row, col: cell.col },
      width: 16,
      height: 16,
    });
    expect(message(host)).toContain("not a picture");
  });
});

describe("a picture's menu and alt text", () => {
  /** The rows of the open context menu, with whether each is disabled. */
  function menu_rows(host: HTMLElement): string[] {
    const menu = host.querySelector<HTMLElement>(".sheetwrite-context-menu");
    if (menu?.style.display !== "block") return [];
    return [...menu.querySelectorAll<HTMLElement>("[data-context-menu-item]")].map(
      (row) =>
        `${row.dataset.contextMenuItem}${row.getAttribute("aria-disabled") === "true" ? " (off)" : ""}`,
    );
  }

  function open_menu(host: HTMLElement, id: string): void {
    picture_frame(host, id).dispatchEvent(
      new MouseEvent("contextmenu", { clientX: 120, clientY: 90, bubbles: true, cancelable: true }),
    );
  }

  it("offers Excel's picture commands, and Bring to Front moves it over the others as one undo step", async () => {
    const { grid, host } = mount_grid();
    await grid.insertPicture(png(10, 10));
    await grid.insertPicture(png(20, 20));
    const [back, front] = grid.getPictures();
    if (!back || !front) throw new Error("expected two pictures");

    open_menu(host, back.id);
    expect(menu_rows(host)).toEqual([
      "cut",
      "copy",
      "paste",
      "bringToFront",
      "sendToBack (off)",
      "editAltText",
      "deletePicture",
    ]);
    host.querySelector<HTMLElement>('[data-context-menu-item="bringToFront"]')?.click();

    expect(grid.getPictures().map((picture) => picture.id)).toEqual([front.id, back.id]);
    const frames = [...host.querySelectorAll<HTMLElement>(".sheetwrite-object[data-picture-id]")];
    expect(frames.map((frame) => frame.dataset.pictureId)).toEqual([front.id, back.id]);
    grid.undo();
    expect(grid.getPictures().map((picture) => picture.id)).toEqual([back.id, front.id]);
  });

  it("opens the menu of a picture a finger holds as the action bar, with the picture's commands", async () => {
    const { grid, host } = mount_grid();
    await grid.insertPicture(png(10, 10));
    const { id } = only_picture(grid);

    picture_frame(host, id).dispatchEvent(
      new PointerEvent("contextmenu", {
        pointerType: "touch",
        clientX: 120,
        clientY: 90,
        bubbles: true,
        cancelable: true,
      }),
    );

    const bar = host.querySelector<HTMLElement>(".sheetwrite-context-menu-bar");
    if (!bar) throw new Error("expected the action bar");
    expect(
      [...bar.querySelectorAll<HTMLElement>("[data-context-menu-item]")].map(
        (row) => row.dataset.contextMenuItem,
      ),
    ).toEqual([
      "cut",
      "copy",
      "paste",
      "bringToFront",
      "sendToBack",
      "editAltText",
      "deletePicture",
    ]);
  });

  it("edits the alt text a screen reader reads, and marks a picture decorative", async () => {
    const { grid, host } = mount_grid();
    await grid.insertPicture(png(10, 10), { altText: "Old" });
    const { id } = only_picture(grid);

    grid.editPictureAltText();
    const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    const text = dialog.querySelector("textarea");
    if (!text) throw new Error("expected the description box");
    expect(text.value).toBe("Old");
    text.value = "  Sales by region, 2024  ";
    await answerDialog(host, "OK");

    expect(only_picture(grid)).toMatchObject({ altText: "Sales by region, 2024" });
    expect(picture_frame(host, id).getAttribute("aria-label")).toBe("Sales by region, 2024");

    grid.editPictureAltText(id);
    const again = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    const box = again.querySelector<HTMLInputElement>('input[type="checkbox"]');
    if (!box) throw new Error("expected Mark as decorative");
    box.click();
    expect(again.querySelector("textarea")?.disabled).toBe(true);
    await answerDialog(host, "OK");

    const decorative = only_picture(grid);
    expect(decorative.decorative).toBe(true);
    expect(decorative.altText).toBeUndefined();
    expect(picture_frame(host, id).getAttribute("aria-label")).toBe("Picture 1, decorative");
    grid.undo();
    expect(only_picture(grid)).toMatchObject({ altText: "Sales by region, 2024" });
  });
});
