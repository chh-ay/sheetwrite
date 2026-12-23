import {
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
} from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

/** Saves `store` and opens the file: the workbook in it has to hold `expected` in A1. */
async function save(store, step, expected) {
  const opened = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(await toXlsxWorkbook(store)));
  const { sheets } = opened.getWorkbook();
  const { resolved } = opened.getCell({ sheet: sheets[0].id, row: 0, col: 0 });
  if (resolved !== expected) {
    throw new Error(`${step}: the saved file has ${resolved} in A1, not ${expected}`);
  }
  return opened;
}

const store = new SheetwriteStore({
  activeSheet: "sales",
  sheets: [
    {
      id: "sales",
      name: "Sales",
      rowCount: 1,
      columns: [{ key: "amount", header: "Amount", width: 80, type: "number" }],
    },
  ],
});
store.applyTransaction({
  patches: [
    {
      op: "set",
      addr: { sheet: "sales", row: 0, col: 0 },
      value: { kind: "literal", value: 5 },
    },
  ],
});

// The first save loads the XLSX code, and opening a file loads the reader's.
const opened = await save(store, "first save", 5);
await save(store, "second save", 5);
await save(opened, "save of an opened file", 5);
await save(store, "save after opening a file", 5);
opened.dispose();
store.dispose();
