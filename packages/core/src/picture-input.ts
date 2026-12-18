// How pictures come in and go out, as Excel takes them: image files from
// Insert › Pictures or a drop on the cells, a paste of an image or of a
// copied picture, and Copy and Cut of a selected picture. A chunk of its
// own, which loads with the first of them.

import { SheetwriteError } from "./errors.js";
import { createPictureId, nextPictureName, pictureAsPng } from "./picture-import.js";
import { PICTURE_TOKEN_TYPE } from "./picture.js";
import type { CellAddress } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { ClipboardOutcome, InsertPictureOptions, InsertPictureResult } from "./types/grid.js";
import type { PictureAnchor, PictureRef, SheetPicture, WorkbookMedia } from "./types/picture.js";
import type { ApplyTransactionResult } from "./types/transaction.js";

export interface PictureInputHost {
  readOnly(): boolean;
  pictures(sheet: string): readonly SheetPicture[] | undefined;
  media(id: string): WorkbookMedia | undefined;
  insert(source: Blob, options: InsertPictureOptions): Promise<InsertPictureResult>;
  /** The size a picture on the active sheet shows at, or null before the pictures are drawn. */
  pictureSize(picture: SheetPicture): { width: number; height: number } | null;
  /**
   * An anchor of `picture`'s mode, `size` large, with its top-left corner at
   * the top-left of `at`; null before the pictures are drawn.
   */
  anchorAt(
    picture: SheetPicture,
    at: CellAddress,
    size: { readonly width: number; readonly height: number },
  ): PictureAnchor | null;
  commit(operations: DocumentOp[]): ApplyTransactionResult;
  select(ref: PictureRef): void;
  /** Show a message the user reads, as a refused paste's. */
  show(message: string): void;
}

/** What a user reads when an image cannot become a picture, by `context.reason`. */
function refusal_text(reason: unknown): string {
  if (reason === "type") {
    return "This file is not a picture Sheetwrite can insert. Use a PNG, JPEG, GIF, WebP, BMP or SVG.";
  }
  if (reason === "size") {
    return "The picture is too large. Sheetwrite takes pictures of up to 5 MB and 16,384 pixels on a side.";
  }
  return "The picture could not be read.";
}

export class PictureInput {
  /** The picture this grid last copied and its size then, which a paste of `token` places again. */
  private copied: {
    readonly token: string;
    readonly picture: SheetPicture;
    readonly size: { readonly width: number; readonly height: number };
  } | null = null;

  constructor(private readonly host: PictureInputHost) {}

  /**
   * Insert each image in order as a picture with its top-left corner at
   * `at`, offset into the cell by `offset` in CSS pixels. An image that
   * cannot become a picture is skipped with a message. Resolves false when
   * any was skipped or refused.
   */
  async insertFiles(
    sources: readonly Blob[],
    at: CellAddress,
    offset: { readonly x: number; readonly y: number } = { x: 0, y: 0 },
  ): Promise<boolean> {
    let is_complete = true;
    for (const source of sources) {
      try {
        const result = await this.host.insert(source, {
          at,
          offsetX: offset.x,
          offsetY: offset.y,
        });
        if (result.status !== "applied") is_complete = false;
      } catch (error) {
        if (!(error instanceof SheetwriteError) || error.code !== "invalid-picture") throw error;
        this.host.show(refusal_text(error.context?.reason));
        is_complete = false;
      }
    }
    return is_complete;
  }

  /**
   * Paste an image from the clipboard at `at`: this grid's own copied
   * picture again when `token` is its copy's, with its alt text, mode and
   * size, or else the image as a new picture.
   */
  async paste(image: Blob, token: string | null, at: CellAddress): Promise<ClipboardOutcome> {
    if (this.host.readOnly()) return "empty";
    const copied = this.copied;
    const anchor =
      copied && token === copied.token && this.host.media(copied.picture.media)
        ? this.host.anchorAt(copied.picture, at, copied.size)
        : null;
    if (copied && anchor) {
      const picture: SheetPicture = {
        ...structuredClone(copied.picture),
        id: createPictureId(),
        name: nextPictureName(this.host.pictures(at.sheet)),
        anchor,
      };
      const result = this.host.commit([{ op: "setPicture", sheet: at.sheet, picture }]);
      if (result.status !== "applied") return "rejected";
      this.host.select({ sheet: at.sheet, id: picture.id });
      return "done";
    }
    return (await this.insertFiles([image], at)) ? "done" : "rejected";
  }

  /**
   * Copy a picture, or Cut it: its image goes to the clipboard as PNG, which
   * other applications paste, with a token that tells this grid its copy.
   */
  async copy(ref: PictureRef, cut: boolean): Promise<ClipboardOutcome> {
    const picture = this.host.pictures(ref.sheet)?.find((entry) => entry.id === ref.id);
    const media = picture && this.host.media(picture.media);
    if (!picture || !media || (cut && this.host.readOnly())) return "empty";
    if (typeof navigator === "undefined" || typeof navigator.clipboard?.write !== "function") {
      return "unsupported";
    }
    const token = `picture-${createPictureId()}`;
    // The write starts at once with the PNG still converting, which keeps
    // the key's or the menu's gesture that some browsers require of it.
    const items: Record<string, Blob | Promise<Blob>> = { "image/png": pictureAsPng(media) };
    if (ClipboardItem.supports?.(PICTURE_TOKEN_TYPE)) {
      items[PICTURE_TOKEN_TYPE] = new Blob([token], { type: "text/plain" });
    }
    const size = this.host.pictureSize(picture);
    try {
      await navigator.clipboard.write([new ClipboardItem(items)]);
    } catch {
      return "blocked";
    }
    this.copied = size && { token, picture: structuredClone(picture), size };
    if (cut) this.host.commit([{ op: "removePicture", sheet: ref.sheet, id: ref.id }]);
    return "done";
  }
}
