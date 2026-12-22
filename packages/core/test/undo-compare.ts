
// Random edits on several sheets; after each one, undo must give back the
// document from before it and redo the document from after it.
import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";

await initSheetwrite();
const ROWS = 14;
const COLS = 6;
const paged = process.env.PAGED === "1";
const column = (key: string) => ({ key, header: key, width: 80, type: "number" as const });
const sheet = (id: string, name: string) => ({ id, name, rowCount: ROWS, columns: Array.from({ length: COLS }, (_, i) => column(`${id}${i}`)) });
const A = (r: number, c: number) => String.fromCharCode(65 + c) + (r + 1);

let seed = 1;
const rnd = (n: number) => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return ((seed >>> 0) >>> 5) % n; };

function make() {
  const at = (id: string, r0: number, c0: number, r1: number, c1: number) => ({ sheet: id, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } });
  const store = new SheetwriteStore(
    { activeSheet: "a", sheets: [sheet("a", "One"), sheet("b", "Two"), sheet("c", "Three")], namedRanges: [{ name: "Rate", range: at("a", 3, 1, 3, 1) }, { name: "Block", range: at("b", 2, 1, 6, 3) }, { name: "Total", formula: "=SUM(One!$A$2:$A$9)" }] } as any,
    undefined,
    paged ? ({ storage: "paged", chunkRows: 16 } as any) : undefined,
  ) as any;
  if (paged) for (const id of ["a", "b", "c"]) store.loadPage(id, 0, [{ start: 0, end: COLS, keys: Array.from({ length: COLS }, (_, i) => `${id}${i}`) }], Array.from({ length: ROWS }, (_, r) => Object.fromEntries(Array.from({ length: COLS }, (_, c) => [`${id}${c}`, r % 3 === 0 ? r * 10 + c : null]))));
  const rejected: any[] = [];
  const controller = new DocumentController({ store, loadable: store, readOnly: () => false, epoch: () => 0, materializeVirtualColumns: (p: any) => p, onMutationRejected: (i: any) => rejected.push(i), onHistoryApplied: () => {} } as any) as any;
  controller.commit([
    ...["Item", "Qty"].map((value, col) => ({ op: "set", addr: { sheet: "c", row: 2, col }, value: { kind: "literal", value } })),
    ...[3, 4, 5].map((value, i) => ({ op: "set", addr: { sheet: "c", row: 3 + i, col: 1 }, value: { kind: "literal", value } })),
    { op: "addTable", table: { id: "t", name: "Sales", range: at("c", 2, 0, 5, 1), headerRow: true, totalsRow: false, columns: [{ id: "k1", name: "Item" }, { id: "k2", name: "Qty" }] } },
  ], "api");
  return { store, controller, rejected };
}

/** Sorted keys, and no empty list or record: an absent list and an empty one are the same document. */
function plain(value: any): any {
  if (Array.isArray(value)) return value.map(plain);
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(Object.keys(value).sort().map((key) => [key, plain(value[key])]).filter(([, v]) => v !== undefined && !(v !== null && typeof v === "object" && Object.keys(v).length === 0)));
}

function lines(store: any): string[] {
  const out: string[] = [];
  const { sheets, ...workbook } = store.getWorkbook();
  const names = (workbook.namedRanges ?? []).map((name: any) => JSON.stringify(plain(name))).sort();
  out.push(`names ${names.join(" ")}`, `workbook ${JSON.stringify(plain({ ...workbook, namedRanges: undefined, activeSheet: undefined }))}`);
  for (const { columns, ...meta } of sheets) {
    out.push(`${meta.id} meta ${JSON.stringify(plain(meta))}`, `${meta.id} columns ${JSON.stringify(plain(columns))}`);
    for (let row = 0; row < meta.rowCount; row++) for (let col = 0; col < columns.length; col++) {
      const addr = { sheet: meta.id, row, col };
      const cell = store.getCell(addr);
      const load = paged ? store.getCellLoadState(addr) : "";
      const text = `${store.getFormula(addr) ?? ""}|${cell.resolved}|${JSON.stringify(cell.style ?? {})}|${JSON.stringify(store.getSpillAnchor(addr) ?? null)}|${load === "unloaded" ? load : ""}`;
      out.push(`${meta.id}!${A(row, col)} ${text}`);
    }
  }
  return out;
}

const short = (p: any): string => p.op === "set" ? `set ${p.addr.sheet}!${A(p.addr.row, p.addr.col)} ${p.value.src ?? p.value.value}` : p.range ? `${p.op} ${p.range.sheet}!${A(p.range.start.row, p.range.start.col)}:${A(p.range.end.row, p.range.end.col)}${p.to ? ` to ${p.to.sheet}!${A(p.to.row, p.to.col)}${p.shift ? " shift" : ""}` : ""}` : JSON.stringify(p, (k, v) => (k === "columns" ? v.length : v));

const RUNS = Number(process.env.RUNS ?? 300);
const LIMIT = Number(process.env.SHOW ?? 2);
const skip = new Set((process.env.SKIP ?? "").split(","));
const failures: Record<string, number> = {};
const tried: Record<string, number> = {};
let compared = 0;
const report = (key: string, run: number, detail: string) => { failures[key] = (failures[key] ?? 0) + 1; if (failures[key]! <= LIMIT) console.log(`${key} (run ${run})\n  ${detail}`); };

for (let run = 1; run <= RUNS; run++) {
  seed = Math.imul(run, 2654435761) | 1;
  for (let i = 0; i < 4; i++) rnd(3);
  const { store, controller, rejected } = make();
  const log: string[] = [];
  for (let step = 0; step < 14; step++) {
    const sheets = store.getWorkbook().sheets;
    const meta = sheets[rnd(sheets.length)];
    const [R, K] = [meta.rowCount, meta.columns.length];
    if (R < 5 || K < 3) break;
    const [r0, c0] = [rnd(R), rnd(K)];
    const [h, w] = [1 + rnd(Math.min(4, R - r0)), 1 + rnd(Math.min(3, K - c0))];
    const range = { sheet: meta.id, start: { row: r0, col: c0 }, end: { row: r0 + h - 1, col: c0 + w - 1 } };
    const area = () => { const [a, b, c, d] = [rnd(R), rnd(R), rnd(K), rnd(K)]; const q = rnd(3) === 0 ? `${sheets[rnd(sheets.length)].name}!` : ""; return `${q}${A(Math.min(a, b), Math.min(c, d))}:${A(Math.max(a, b), Math.max(c, d))}`; };
    const cell = () => (rnd(3) === 0 ? `${sheets[rnd(sheets.length)].name}!` : "") + A(rnd(R), rnd(K));
    const formulas = [() => `=SUM(${area()})`, () => `=${cell()}+1`, () => `=${area()}*2`, () => `=SEQUENCE(${1 + rnd(3)},${1 + rnd(2)})`, () => "=Rate*2", () => "=SUM(Block)", () => "=Total+1", () => "=SUM(Sales[Qty])", () => `=COUNTA(${area()})`];
    const target = sheets[rnd(sheets.length)];
    const to = { sheet: target.id, row: rnd(Math.max(1, target.rowCount - h + 1)), col: rnd(Math.max(1, target.columns.length - w + 1)) };
    const addr = { sheet: meta.id, row: r0, col: c0 };
    const makers: Array<() => any> = [
      ...Array.from({ length: 5 }, () => () => ({ op: "set", addr, value: { kind: "formula", src: formulas[rnd(formulas.length)]!() } })),
      ...Array.from({ length: 3 }, () => () => ({ op: "set", addr, value: { kind: "literal", value: rnd(9) }, ...(rnd(2) ? { style: { bold: true } } : {}) })),
      () => ({ op: "clearRange", range }),
      () => ({ op: "addRows", sheet: meta.id, at: r0, count: h }),
      () => ({ op: "removeRows", sheet: meta.id, at: r0, count: h }),
      () => ({ op: "addColumns", sheet: meta.id, at: c0, columns: [column(`n${run}_${step}`)] }),
      () => ({ op: "removeColumns", sheet: meta.id, at: c0, count: w }),
      () => ({ op: "moveRows", sheet: meta.id, from: r0, count: h, to: rnd(R - h + 1) }),
      () => ({ op: "moveColumns", sheet: meta.id, from: c0, count: w, to: rnd(K - w + 1) }),
      () => ({ op: "moveCells", range, to }),
      () => ({ op: "permuteRows", range, encoding: "u32le-base64-v1", order: Buffer.from(new Uint32Array(Array.from({ length: h }, (_, i) => h - 1 - i)).buffer).toString("base64") }),
      () => ({ op: "removeSheet", sheet: meta.id }),
      () => ({ op: "renameSheet", sheet: meta.id, name: `N${step}` }),
    ];
    const patch = makers[rnd(makers.length)]!();
    if (skip.has(patch.op) || (patch.op === "removeSheet" && sheets.length < 2)) continue;
    const before = lines(store);
    const depth = controller.lastUndo;
    let status: string;
    try { status = controller.commit([patch], "api").status; } catch (error) { report(`${patch.op} throws`, run, `${short(patch)}: ${error}`); break; }
    if (status !== "applied") {
      if (lines(store).join("\n") !== before.join("\n")) { report(`${patch.op} ${status} but changed`, run, short(patch)); break; }
      continue;
    }
    log.push(short(patch));
    tried[patch.op] = (tried[patch.op] ?? 0) + 1;
    const after = lines(store);
    if (store.circularReferences().length > 0) break;
    void depth;
    const check = (want: string[], what: string) => {
      compared++;
      const got = lines(store);
      if (got.join("\n") === want.join("\n")) return true;
      const wrong = got.length === want.length ? want.map((line, i) => (line === got[i] ? "" : `${line}   =>   ${got[i]}`)).filter(Boolean) : [`${want.length} lines => ${got.length}`];
      report(`${what} ${patch.op}`, run, `${wrong.length} differ: ${wrong.slice(0, 2).map((s) => s.slice(0, 330)).join("\n    ")}\n  edits: ${log.join(" ; ")}${rejected.length ? ` rejected ${JSON.stringify(rejected.at(-1)).slice(0, 200)}` : ""}`);
      return false;
    };
    controller.undo();
    if (!check(before, "undo")) break;
    controller.redo();
    if (!check(after, "redo")) break;
  }
  controller.destroy();
  store.dispose();
}
console.log(JSON.stringify({ runs: RUNS, paged, compared, tried, failures }));
