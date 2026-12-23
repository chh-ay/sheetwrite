/** Declared by `@sheetwrite/wasm`, whose loader takes the download over. */
const DOWNLOAD = "sheetwriteEngineDownload" satisfies keyof typeof globalThis;

/**
 * The script that starts the engine's download; `address` is JavaScript. The
 * result has no `<`, so it can't end the `<script>` it is in.
 */
export function download_script(address: string): string {
  return `${DOWNLOAD}=fetch(${address.replaceAll("<", "\\u003c")}).catch(()=>{})`;
}

/** Tells the development note that the page takes care of the download, though not in this build. */
export const NO_DOWNLOAD_SCRIPT = `${DOWNLOAD}=null`;
