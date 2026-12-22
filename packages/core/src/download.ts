import { h } from "./dom.js";
import type { Scope } from "./scope.js";

/**
 * Trigger a browser download from in-memory bytes. The temporary anchor is
 * removed and its object URL is scheduled for revocation even when DOM append or
 * click throws.
 *
 * @param bytes - File contents, also as a `Blob`; a string is saved as its text.
 * @param filename - Name the browser offers for the saved file, such as `report.xlsx`.
 * @param mime - MIME type of the file, such as `text/csv`.
 */
export function downloadBytes(
  bytes: Uint8Array | Blob | string,
  filename: string,
  mime: string,
): void {
  start_download(bytes, filename, mime, (revoke) => setTimeout(revoke, 0));
}

/**
 * {@link downloadBytes} for a download that `owner` starts: when `owner`
 * closes before the deferred revoke, it revokes the object URL at once, so
 * no URL and no timer outlives it.
 */
export function downloadBytesIn(
  owner: Scope,
  bytes: Uint8Array | Blob | string,
  filename: string,
  mime: string,
): void {
  start_download(bytes, filename, mime, (revoke) => owner.disposeAfter(revoke, 0));
}

function start_download(
  bytes: Uint8Array | Blob | string,
  filename: string,
  mime: string,
  schedule_revoke: (revoke: () => void) => void,
): void {
  if (typeof document === "undefined") {
    throw new Error("Sheetwrite: downloadBytes requires a browser environment");
  }

  const needs_copy =
    bytes instanceof Uint8Array &&
    typeof SharedArrayBuffer !== "undefined" &&
    bytes.buffer instanceof SharedArrayBuffer;
  const part: BlobPart = needs_copy ? new Uint8Array(bytes) : (bytes as BlobPart);
  const blob = new Blob([part], { type: mime });
  const url = URL.createObjectURL(blob);
  let anchor: HTMLAnchorElement | undefined;
  try {
    anchor = h("a", { href: url, download: filename });
    document.body.appendChild(anchor);
    anchor.click();
  } finally {
    try {
      anchor?.remove();
    } finally {
      // A synchronous revoke can race download navigation in some engines.
      schedule_revoke(() => URL.revokeObjectURL(url));
    }
  }
}
