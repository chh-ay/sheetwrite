/** Points developers to the script that lets a page download the engine beside its JavaScript. */
import { isDevelopmentBuild } from "./development-build.js";

let is_noted = false;

/**
 * In development, tells once how a page that starts with a sheet gets the
 * engine sooner. A sheet opened after the page has loaded doesn't need it.
 */
export function note_late_download(): void {
  if (is_noted || !isDevelopmentBuild()) return;
  is_noted = true;

  const is_page_loading = globalThis.document?.readyState === "interactive";
  if (!is_page_loading || globalThis.sheetwriteEngineDownload !== undefined) return;

  console.info(
    "Sheetwrite: this page starts with a sheet, but downloads the engine only after its JavaScript. " +
      "On a first visit, the sheet then appears later than with Sheetwrite 0.8. " +
      "One line lets both load at the same time: https://www.sheetwrite.dev/docs/start/first-load/",
  );
}
