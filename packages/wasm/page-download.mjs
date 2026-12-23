/**
 * The engine download a page's HTML starts before any script has loaded
 * (`engineDownloadScript` of `@sheetwrite/core/engine-download`).
 */

/**
 * The address the engine loads from; undefined for bytes and compiled modules.
 * @param {unknown} source @param {string} own The address of the package's own engine.
 */
function address_of(source, own) {
  if (source === undefined) return own;
  if (typeof source === "string" || source instanceof URL) {
    return new URL(source, globalThis.document?.baseURI ?? globalThis.location?.href).href;
  }

  return source instanceof Request ? source.url : undefined;
}

/**
 * Takes the page's download over, once: a response can be read only once. Returns undefined when
 * there is none or it isn't the engine `source` names, such as an error page or the engine of
 * another version, so the caller fetches its own.
 * @param {unknown} source @param {string} own
 * @returns {Promise<Response | undefined>}
 */
export async function takePageDownload(source, own) {
  const download = globalThis.sheetwriteEngineDownload;
  const address = address_of(source, own);
  if (!download || address === undefined) return undefined;

  globalThis.sheetwriteEngineDownload = null;
  let response;
  try {
    response = await download;
  } catch {
    return undefined;
  }

  if (!(response instanceof Response)) return undefined;
  const is_page = response.headers.get("Content-Type")?.startsWith("text/html") ?? false;
  if (response.ok && response.url === address && !is_page) return response;

  response.body?.cancel().catch(() => {});
  return undefined;
}
