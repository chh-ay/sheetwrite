// How the object layer draws a picture: an image element over one object
// URL per image, shared by every frame and pane copy that shows it.

import { h } from "./dom.js";
import type { MountedChart } from "./types/chart.js";
import type { SheetPicture, WorkbookMedia } from "./types/picture.js";

/** Excel's own words when a picture's image cannot be drawn. */
const BROKEN_PICTURE_TEXT = "The picture can't be displayed.";

export class PictureImages {
  /**
   * One object URL per image the pictures show, with how many pictures and
   * pane copies use it, so the bytes decode once and are freed with the last.
   */
  private readonly urls = new Map<string, { url: string; uses: number }>();

  constructor(private readonly media: (id: string) => WorkbookMedia | undefined) {}

  /**
   * Draw a picture's image into `host`. The image decodes off the main
   * thread (`decoding="async"`); one that cannot be drawn shows Excel's text
   * and marks `frame` broken.
   */
  draw(host: HTMLElement, frame: HTMLElement, picture: SheetPicture): MountedChart {
    const media_id = picture.media;
    const url = this.acquire(media_id);
    const image = h("img", {
      class: "sheetwrite-picture-image",
      alt: "",
      draggable: false,
      decoding: "async",
    });
    const show_broken = (): void => {
      frame.toggleAttribute("data-broken", true);
      host.replaceChildren(h("div", "sheetwrite-object-fallback", BROKEN_PICTURE_TEXT));
    };
    if (url === null) show_broken();
    else {
      image.addEventListener("error", show_broken, { once: true });
      image.src = url;
      host.append(image);
    }
    return {
      resize: () => {},
      dispose: () => {
        if (url !== null) this.release(media_id);
      },
    };
  }

  /** The object URL of an image, made the first time a frame shows it; null when the workbook has no such image. */
  private acquire(media_id: string): string | null {
    const held = this.urls.get(media_id);
    if (held) {
      held.uses += 1;
      return held.url;
    }
    const media = this.media(media_id);
    if (!media) return null;
    const blob = new Blob([Uint8Array.fromBase64(media.data)], { type: media.type });
    const url = URL.createObjectURL(blob);
    this.urls.set(media_id, { url, uses: 1 });
    return url;
  }

  private release(media_id: string): void {
    const held = this.urls.get(media_id);
    if (!held) return;
    held.uses -= 1;
    if (held.uses > 0) return;
    URL.revokeObjectURL(held.url);
    this.urls.delete(media_id);
  }
}
