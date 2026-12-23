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
  if (!download || address === undefined) return undefined;

  globalThis.sheetwriteEngineDownload = null;
  const response = await download.response;
  if (!response) return undefined;

  const is_page = response.headers.get("Content-Type")?.startsWith("text/html") ?? false;
  if (response.ok && address_of(download.address) === address && !is_page) return response;

  // Nobody reads this answer, so it doesn't matter how stopping it ends.
  response.body?.cancel().catch(() => {});
  return undefined;
}
