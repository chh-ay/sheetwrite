// Enters a formula in a cell or as a name, then prints what the cell shows and reads A1 again.
import { CellStore, load } from "../loader-node.mjs";

await load();

const [place, formula] = process.argv.slice(2);
const store = new CellStore();
const sheet = store.addSheet(4, 4);
store.setNumber(sheet, 0, 0, 7, 0);

/** @param {number} row @param {number} column */
function shown(row, column) {
  const cell = store.getCell(sheet, row, column);
  const value = cell.string ?? cell.num;
  cell.free();
  return value;
}

try {
  if (place === "name") store.setNames(["Long", formula], Int32Array.of(-1, -1, 0, 0, 0, 0));
  store.setFormula(sheet, 3, 3, place === "name" ? "=Long" : formula, 0);
  store.recompute(sheet);
  console.log(shown(3, 3));
} catch (error) {
  console.log(String(error));
}
console.log(`A1 ${shown(0, 0)}`);
