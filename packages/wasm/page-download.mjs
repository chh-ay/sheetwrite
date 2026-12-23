/**
 * The engine download a page's HTML starts before any script has loaded
 * (`engineDownloadScript` of `@sheetwrite/core/engine-download`).
 */

/**
 * The address the engine loads from; undefined for bytes and compiled modules.
 * @param {unknown} source
 */
function address_of(source) {
  if (typeof source === "string" || source instanceof URL) {
    return new URL(source, globalThis.document?.baseURI ?? globalThis.location?.href).href;
  }

  return source instanceof Request ? source.url : undefined;
}

/** True when the bundler built for development; without a bundler, a browser has no `process`. */
function is_development_build() {
  try {
    return process.env.NODE_ENV === "development";
  } catch (error) {
    if (error instanceof ReferenceError) return false;
    throw error;
  }
}

/**
 * In development, tells how a page that starts with a sheet gets the engine sooner. A sheet
 * opened after the page has loaded doesn't need it.
 */
function note_late_download() {
  if (globalThis.document?.readyState !== "interactive" || !is_development_build()) return;

  console.info(
    "Sheetwrite: this page starts with a sheet, but downloads the engine only after its JavaScript. " +
      "On a first visit, the sheet then appears later than with Sheetwrite 0.8. " +
      "One line lets both load at the same time: https://www.sheetwrite.dev/docs/start/first-load/",
  );
}

/**
 * Takes the page's download over, once: a response can be read only once. Returns undefined when
 * there is none or it isn't the engine `source` names, such as an error page or the engine of
 * another version, so the caller fetches its own.
 * @param {unknown} source
 * @returns {Promise<Response | undefined>}
 */
export async function takePageDownload(source) {
  const download = globalThis.sheetwriteEngineDownload;
  const address = address_of(source);
  if (address === undefined) return undefined;

  globalThis.sheetwriteEngineDownload = null;
  if (download === undefined) note_late_download();
  if (!download) return undefined;
  if (download.address.href !== address) {
    // The engine doesn't wait for the answer from another address.
    void download.response.then(stop);
    return undefined;
  }

  const response = await download.response;
  if (!response) return undefined;

  const is_page = response.headers.get("Content-Type")?.startsWith("text/html") ?? false;
  if (response.ok && !is_page) return response;

  stop(response);
  return undefined;
}

/**
 * Stops an answer that nobody reads, so it doesn't matter how the stopping ends.
 * @param {Response | void} response
 */
function stop(response) {
  response?.body?.cancel().catch(() => {});
}
