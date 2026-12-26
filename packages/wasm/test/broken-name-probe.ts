// Breaks a name while the code for objects is not there, in a process of its own: see
// families-probe.ts.
import { CellStore, families, load } from "../loader-node.mjs";

await load();

const edit_options = JSON.stringify({
  onRefusedCell: "rejectBatch",
  permissions: [],
  ignoreValidation: false,
});
const undo_options = JSON.stringify({ onRefusedCell: "skip", permissions: [] });

/** Two sheets, and `Rate` for `A3:B3` of the second one. */
const workbook = (): { store: CellStore; second: number } => {
  const store = new CellStore();
  store.setSheetName(store.addSheet(4, 8), "s1", "First");
  const second = store.addSheet(4, 8);
  store.setSheetName(second, "s2", "Second");

  const target = { cells: { sheetId: "s2", area: "A3:B3" } };
  store.changeObjects(
    JSON.stringify([{ type: "name", put: { id: "n1", name: "Rate", target } }]),
    false,
  );
  return { store, second };
};
const status = (answer: string): string => JSON.parse(answer).status;
const remove_row = (store: CellStore, row: number): string =>
  status(
    store.edit(
      JSON.stringify([{ action: "deleteCells", target: `Second!${row}:${row}` }]),
      edit_options,
      [],
    ),
  );

const { store } = workbook();
const row_goes = [
  remove_row(store, 3),
  remove_row(store, 1),
  status(store.undo(undo_options)),
  status(store.undo(undo_options)),
  status(store.redo(undo_options)),
  status(store.redo(undo_options)),
];

const other = workbook();
other.store.removeSheet(other.second);
const move_on_first = JSON.stringify([{ action: "deleteCells", target: "First!1:1" }]);
const sheet_goes = [
  status(other.store.edit(move_on_first, edit_options, [])),
  status(other.store.undo(undo_options)),
  status(other.store.redo(undo_options)),
];

console.log(
  JSON.stringify({
    "row 3 goes": row_goes,
    "its sheet goes": sheet_goes,
    loaded: families.isResident("objects"),
  }),
);
