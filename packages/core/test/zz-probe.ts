import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { DocumentOp } from "../src/types/document.js";
await initSheetwrite();
const area = (r0: number, c0: number, r1: number, c1: number, sheet = "a") => ({ sheet, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } });
function run(label: string, setup: DocumentOp[], op: DocumentOp) {
  const sheet = (id: string, name: string) => ({ id, name, rowCount: 14, columns: [..."abcdefghijkl"].map((key) => ({ key, header: key, width: 80, type: "general" as const })) });
  const store = new SheetwriteStore({ activeSheet: "a", sheets: [sheet("a", "One"), sheet("b", "Two")] });
  const c = new DocumentController({ store, readOnly: () => false, epoch: () => 0, materializeVirtualColumns: (p) => p, onMutationRejected: (i) => console.log("REFUSED", JSON.stringify(i)), onHistoryApplied: () => {} });
  c.commit(setup, "api");
  const before = JSON.stringify(store.exportSnapshot());
  const status = c.commit([op], "api").status;
  const after = JSON.stringify(store.exportSnapshot());
  try { c.undo(); const u = JSON.stringify(store.exportSnapshot()) === before; c.redo(); console.log(label, status, "undo", u, "redo", JSON.stringify(store.exportSnapshot()) === after); }
  catch (e) { console.log(label, status, "THROWS", String(e)); }
}
run("3 split name", [{ op: "setNamedRange", namedRange: { name: "Total", range: area(0, 7, 1, 9) } }], { op: "moveColumns", sheet: "a", from: 6, count: 2, to: 7 });
run("3b", [{ op: "setNamedRange", namedRange: { name: "Total", range: area(0, 7, 1, 9) } }], { op: "moveColumns", sheet: "a", from: 6, count: 2, to: 9 });
run("4 ref cell", [{ op: "set", addr: { sheet: "b", row: 2, col: 2 }, value: { kind: "ref", target: { sheet: "a", row: 3, col: 1 } } }], { op: "removeRows", sheet: "a", at: 3, count: 1 });
run("6 exception", [{ op: "setNamedRange", namedRange: { name: "Rate", range: area(1, 5, 1, 5) } }], { op: "moveCells", range: area(1, 10, 2, 10), to: { sheet: "a", row: 1, col: 0 }, shift: true });
run("5 quotes", [{ op: "set", addr: { sheet: "a", row: 0, col: 0 }, value: { kind: "formula", src: "='Two'!$C$4" } }], { op: "renameSheet", sheet: "b", name: "New 1" });
