// Edits a workbook without objects while no split-off code is there, in a process of its own: see
// families-probe.ts.
import { CellStore, families, load, packCellBlock } from "../loader-node.mjs";

await load();
const store = new CellStore();
const sheet = store.addSheet(4, 20);
store.setSheetName(sheet, "s", "Data");

const edit_options = JSON.stringify({
  onRefusedCell: "rejectBatch",
  permissions: [],
  ignoreValidation: false,
});
const undo_options = JSON.stringify({ onRefusedCell: "skip", permissions: [] });
const steps: string[] = [];

/** The status, then the formula and its value where they stand, or the problem codes. */
const tell = (answer: string): void => {
  const { status, problems }: { status: string; problems: { code: string }[] } = JSON.parse(answer);
  const codes = problems.map(({ code }) => ` ${code}`).join("");
  const formulas = [4, 5].flatMap((row) => {
    const source = store.formulaSource(sheet, row, 0);
    if (source === undefined) return [];

    const cell = store.getCell(sheet, row, 0);
    const value = cell.string ?? cell.num;
    cell.free();
    return [` A${row + 1} ${source} ${value}`];
  });
  steps.push(`${status}${codes}${formulas.join("")}`);
};
const edit = (one: object): void => tell(store.edit(JSON.stringify([one]), edit_options, []));

// C1:D3, column by column: 1.5, "é", TRUE, blank, =C1*2 and "b".
const block = packCellBlock({
  rows: 3,
  cols: 2,
  kinds: Uint8Array.of(1, 2, 3, 0, 0, 2),
  numbers: Float64Array.of(1.5, 0, 1, 0, 0, 0),
  texts: [undefined, "é", undefined, undefined, undefined, "b"],
  formulaOffsets: Uint32Array.of(4),
  formulaSources: ["=C1*2"],
});
const write = { action: "writeCells", target: "Data!C1:D3", values: { block: 0 } };
const written = JSON.parse(store.edit(JSON.stringify([write]), edit_options, [block]));
const pasted = [0, 1, 2, 3, 4, 5].map((place) => {
  const cell = store.getCell(sheet, place % 3, 2 + Math.floor(place / 3));
  const shown = cell.string ?? (cell.kind === 0 ? null : cell.num);
  cell.free();
  return shown;
});

// The texts that an editor opens with: of C1:D3, and of a percentage and a text like a number.
edit({ action: "enterText", target: "Data!B9", text: "12.5%" });
edit({ action: "enterText", target: "Data!B10", text: "'007" });
const places = [
  [0, 2],
  [1, 2],
  [2, 2],
  [0, 3],
  [1, 3],
  [2, 3],
  [8, 1],
  [9, 1],
] as const;
const editor_texts = places.map(([row, column]) => store.inputText("s", row, column));
steps.length = 0;
const last_filled = [...store.lastFilledCell("s")];
store.setLocales([]);
let refused_table = "";
try {
  store.setLocales(["sv-SE", ","]);
} catch (error) {
  refused_table = String(error);
}

edit({ action: "enterText", target: "Data!A1", text: "7" });
edit({ action: "enterText", target: "Data!A5", text: "=SUM(A1:A3)" });
const insert = { action: "insertCells", target: "Data!2:2" };
tell(store.check(JSON.stringify([insert]), edit_options, []));
edit(insert);
tell(store.undo(undo_options));
tell(store.undo(undo_options));
tell(store.redo(undo_options));
tell(store.redo(undo_options));

const loaded = (["objects", "lambda", "pivot"] as const).filter((name) =>
  families.isResident(name),
);
const texts = { editor_texts, last_filled, refused_table };
console.log(JSON.stringify({ paste: written.status, pasted, ...texts, steps, loaded }));
