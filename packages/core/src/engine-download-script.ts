/** Declared by `@sheetwrite/wasm`, whose loader takes the download over. */
const DOWNLOAD = "sheetwriteEngineDownload" satisfies keyof typeof globalThis;

/**
 * The script that starts the downloads of the engine's files; `addresses` is
 * JavaScript for their list. Each file waits until the one before it is there:
 * the first shows the first values, and a second one beside it would delay it
 * and the app's own JavaScript. The script makes the addresses absolute at
 * once, because a router may change the page's own before the loader compares
 * them. The result has no `<`, so it can't end the `<script>` it is in.
 */
export function download_script(addresses: string): string {
  const start =
    "file=>{const address=new URL(file,document.baseURI)," +
    "response=before.then(()=>fetch(address)).catch(()=>{});" +
    "before=response.then(answer=>answer?.clone().arrayBuffer()).catch(()=>{});" +
    "return{address,response}}";
  const list = addresses.replaceAll("<", "\\u003c");
  return `{let before=Promise.resolve();${DOWNLOAD}=${list}.map(${start})}`;
}

/** Tells the development note that the page takes care of the download, though not in this build. */
export const NO_DOWNLOAD_SCRIPT = `${DOWNLOAD}=null`;
