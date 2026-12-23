// Starts the engine as a page does and prints the console notes. `late-download.test.ts` runs it in
// a process of its own: the first start of a process decides.
import { engineDownloadScript } from "../src/engine-download.js";
import { initSheetwrite } from "../src/index.js";

const [readyState = "", early = ""] = process.argv.slice(2);
Object.assign(globalThis, { document: { readyState, baseURI: "http://localhost/" } });
if (early === "early") {
  // Runs the script's text, as the page's HTML does.
  (0, eval)(engineDownloadScript("data:application/wasm,"));
}

const notes: unknown[] = [];
console.info = (note: unknown) => notes.push(note);
await initSheetwrite();
await initSheetwrite();
console.log(JSON.stringify(notes));
