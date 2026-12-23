// Starts the engine as a page does and prints the console notes. `late-download.test.ts` runs it in
// a process of its own: the first start of a process decides.
import { runInThisContext } from "node:vm";

import { engineDownloadScript } from "../src/engine-download.js";
import { initSheetwrite } from "../src/index.js";

const [ready_state = "", early = ""] = process.argv.slice(2);
Object.assign(globalThis, { document: { readyState: ready_state, baseURI: "http://localhost/" } });
if (early === "early") {
  // Runs the script's text, as the page's HTML does.
  runInThisContext(engineDownloadScript("data:application/wasm,"));
}

const notes: unknown[] = [];
console.info = (note: unknown) => notes.push(note);
await initSheetwrite();
await initSheetwrite();
console.log(JSON.stringify(notes));
