/**
 * `#history-file` outside Bun: where the Node history loader reads the diff
 * kernel. It is apart from `#engine-files` so that a server bundle of the
 * engine, which emits each literal `new URL()` of a `.wasm` file as an asset,
 * leaves out the kernel unless the app uses version history.
 */
export function historyFile() {
  return new URL("./pkg-history/sheetwrite_history_bg.wasm", import.meta.url);
}
