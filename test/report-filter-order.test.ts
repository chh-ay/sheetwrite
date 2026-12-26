// Excel's files with the report filters in another order than the source's columns: opened in a grid,
// D2 changed from 10 to 11, saved. I2 is `=G2`, the first filter's choice.
// Run from a checkout's root with NAME, CORE, XLSX, FFLATE and FOLDER (the files and inputs.json).
import { test } from "bun:test";
const { strFromU8, unzipSync } = await import(process.env.FFLATE ?? "fflate");
import { installCanvasTestStubs } from "../packages/core/src/testing.js";

const core = await import(process.env.CORE ?? "");
const { xlsxAddon } = await import(process.env.XLSX ?? "");
const folder = process.env.FOLDER ?? "";

function filters(file: Uint8Array): string {
  const parts = unzipSync(file);
  const text = (name: string) => strFromU8(parts[name] ?? new Uint8Array());
  const tables = Object.keys(parts).filter((name) => /^xl\/pivotTables\/pivotTable\d+\.xml$/.test(name));
  return tables.map((name) => {
    const cache = /pivotCacheDefinition\d+\.xml/.exec(text(name.replace("pivotTables/", "pivotTables/_rels/") + ".rels"))?.[0];
    const names = [...text(`xl/pivotCache/${cache}`).matchAll(/<cacheField [^>]*?name="([^"]*)"/g)].map((one) => one[1]);
    return [...text(name).matchAll(/<pageField [^>]*?fld="(\d+)"/g)].map((one) => names[Number(one[1])]).join(", ");
  }).join(" | ") || "no pivot table";
}

test("order of report filters", async () => {
  installCanvasTestStubs();
  await core.initSheetwrite({ addons: [xlsxAddon()] });
  for (const file of await Bun.file(`${folder}/inputs.json`).json()) {
    const short = file.split("/").pop().slice(0, 7);
    const bytes = new Uint8Array(await Bun.file(file).arrayBuffer());
    const warnings: string[] = [];
    const onWarning = (one: any) => warnings.push(one.message);
    const snapshot = await core.fromXlsxWorkbook(bytes.slice().buffer, { onWarning });
    const host = document.createElement("div");
    Object.assign(host.style, { width: "800px", height: "600px" });
    document.body.append(host);
    const grid =
      process.env.NAME === "0.8.1"
        ? await core.createGridFromSnapshot(host, snapshot)
        : await core.createGrid(host, { snapshot });
    await new Promise((resolve) => setTimeout(resolve, 150));
    const sheet = snapshot.sheets[0].id;
    const rows = () => [1, 2].map((row) => [5, 6].map((col) => grid.getCellText({ sheet, row, col })).join("=")).join(", ") + "; =G2 shows " + grid.getCellText({ sheet, row: 1, col: 8 });
    console.log(process.env.NAME, short, "Excel's file:", filters(bytes), "(F2=Month G2=2, =G2 is 2)");
    console.log(process.env.NAME, short, "opened:", rows());
    const at = { sheet, row: 1, col: 3 };
    if (grid.setCell) grid.setCell(at, 11);
    else console.log("no setCell:", Object.keys(grid).filter((name) => /cell|value|edit/i.test(name)).join(" "));
    await new Promise((resolve) => setTimeout(resolve, 100));
    console.log(process.env.NAME, short, "D2 now:", grid.getCellText(at), "|", rows());
    const saved = new Uint8Array(await core.toXlsxWorkbook(grid.exportSnapshot(), { onWarning }));
    await Bun.write(`${folder}/${process.env.NAME}-${short}.xlsx`, saved);
    console.log(process.env.NAME, short, "saved:", filters(saved), "| warnings:", JSON.stringify(warnings));
  }
}, 60_000);
