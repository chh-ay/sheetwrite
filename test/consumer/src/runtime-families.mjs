// Engine options apply once per process, so preloading has its own runtime check.
import { initSheetwrite, loadEngineFamilies, SheetwriteStore } from "@sheetwrite/core";
import { FAMILY_NAMES, families } from "@sheetwrite/wasm";

await initSheetwrite({ engine: { preload: "all" } });
await loadEngineFamilies(["lambda", "array"]);
const missing = FAMILY_NAMES.filter((name) => !families.isResident(name));
if (missing.length > 0) {
  throw new Error(`The packed engine families ${missing.join(", ")} are not resident`);
}

const rows = 3;
const store = new SheetwriteStore(
  {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet1",
        rowCount: rows,
        columns: [
          { key: "value", header: "Value", width: 80, type: "number" },
          { key: "result", header: "Result", width: 80, type: "number" },
        ],
      },
    ],
  },
  { rowCount: rows, columns: { value: Float64Array.from([2, 4, 9]) } },
);
store.applyTransaction({
  patches: [
    {
      op: "set",
      addr: { sheet: "s1", row: 0, col: 1 },
      value: { kind: "formula", src: "=REDUCE(0,A1:A3,LAMBDA(total,x,total+x))" },
    },
  ],
});
const result = store.getCell({ sheet: "s1", row: 0, col: 1 }).resolved;
if (result !== 15) {
  throw new Error(`The packed engine returned ${JSON.stringify(result)} instead of 15`);
}
store.dispose();
process.stdout.write("Packed engine families check passed\n");
