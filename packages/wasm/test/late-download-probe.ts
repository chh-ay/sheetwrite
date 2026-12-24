// Starts two engines as a page does and prints the console notes. `late-download.test.ts` runs it
// in a process of its own: the first download of a process decides.
import { createEngine } from "../loader-browser.mjs";

const ENGINE = new URL("../pkg/sheetwrite_wasm_bg.wasm", import.meta.url);

const [ready_state = "", start = ""] = process.argv.slice(2);
Object.assign(globalThis, { document: { readyState: ready_state, baseURI: "http://localhost/" } });
if (start === "early") {
  globalThis.sheetwriteEngineDownload = [{ address: ENGINE, response: fetch(ENGINE) }];
}

const notes: unknown[] = [];
console.info = (note: unknown) => notes.push(note);
for (let started = 0; started < 2; started++) {
  const engine = await createEngine(
    start === "bytes" ? await Bun.file(ENGINE).arrayBuffer() : undefined,
  );
  engine.retire();
}
console.log(JSON.stringify(notes));
