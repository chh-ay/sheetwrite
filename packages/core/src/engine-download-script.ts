/** Declared by `@sheetwrite/wasm`, whose loader takes the download over. */
const DOWNLOAD = "sheetwriteEngineDownload" satisfies keyof typeof globalThis;

/**
 * The script that starts the downloads of the engine's files; `addresses` is
 * JavaScript for their list, the file for the first values first. It makes the
 * addresses absolute at once, because a router may change the page's own
 * before the loader compares them. The result has no `<`, so it can't end the
 * `<script>` it is in.
 */
export function download_script(addresses: string): string {
  const start =
    "(file,later)=>{const address=new URL(file,document.baseURI);" +
    'return{address,response:fetch(address,{priority:later?"low":"auto"}).catch(()=>{})}}';
  return `${DOWNLOAD}=${addresses.replaceAll("<", "\\u003c")}.map(${start})`;
}

/** Tells the development note that the page takes care of the download, though not in this build. */
export const NO_DOWNLOAD_SCRIPT = `${DOWNLOAD}=null`;
