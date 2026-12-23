import { expect, it } from "bun:test";

import {
  fromXlsxTable,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxTable,
  toXlsxWorkbook,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { book, sheet, valuesOf } from "./workbook-fixtures.js";

it("installs every backend through initSheetwrite, and a repeated install is a no-op", async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
  await initSheetwrite({ addons: [xlsxAddon()] });

  const snapshot = book([
    sheet("s", "Table", [["registered"]], {
      columns: [{ key: "value", header: "Value", width: 80, type: "text" }],
    }),
  ]);
  const store = SheetwriteStore.fromSnapshot(snapshot);
  const table_bytes = await toXlsxTable(store.getWorkbook(), store);
  expect(await fromXlsxTable(table_bytes)).toEqual({
    rowCount: 1,
    columns: { Value: ["registered"] },
  });
  expect(valuesOf(await fromXlsxWorkbook(await toXlsxWorkbook(snapshot)))).toEqual([
    { kind: "literal", value: "registered" },
  ]);
  store.dispose();
});

const source = (path: string) => JSON.stringify(new URL(path, import.meta.url).pathname);

/** The JSON that `script` writes in a process of its own, because a loaded codec stays for the whole process. */
async function run_without_codec(script: string): Promise<unknown> {
  const child = Bun.spawn(["bun", "-e", script], {
    cwd: new URL("../", import.meta.url).pathname,
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr, exit_code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);

  expect(exit_code, stderr).toBe(0);
  return JSON.parse(stdout);
}

it("rejects the call whose codec chunk fails to load, and loads it again on the next call", async () => {
  // A Bun plugin fails the codec's first load, as a dropped network request would.
  const script = `
    import { fromXlsxWorkbook, initSheetwrite, toXlsxWorkbook } from "@sheetwrite/core";
    let loads = 0;
    Bun.plugin({
      name: "flaky-codec",
      setup(build) {
        build.onLoad({ filter: /\\/xlsx\\/src\\/codec\\.ts$/ }, async ({ path }) => {
          loads += 1;
          if (loads === 1) throw new TypeError("codec chunk unavailable");
          return { contents: await Bun.file(path).text(), loader: "ts" };
        });
      },
    });
    const { xlsxAddon } = await import(${source("../src/index.ts")});
    const { book, sheet, valuesOf } = await import(${source("./workbook-fixtures.ts")});
    await initSheetwrite({ addons: [xlsxAddon()] });
    const snapshot = book([sheet("s", "Sheet1", [["retried"]])]);
    const first = await toXlsxWorkbook(snapshot).then(
      () => "loaded",
      (error) => error.message,
    );
    const values = valuesOf(await fromXlsxWorkbook(await toXlsxWorkbook(snapshot)));
    process.stdout.write(JSON.stringify({ first, values }));
  `;

  expect(await run_without_codec(script)).toEqual({
    first: "codec chunk unavailable",
    values: [{ kind: "literal", value: "retried" }],
  });
});

it("saves the results that the workbook shows, also in the first export", async () => {
  // A second calculation of RAND would give another number.
  const script = `
    import { initSheetwrite, SheetwriteStore, toXlsxWorkbook } from "@sheetwrite/core";
    import { strFromU8, unzipSync } from "fflate";
    const { xlsxAddon } = await import(${source("../src/index.ts")});
    const { book, formula, sheet } = await import(${source("./workbook-fixtures.ts")});
    await initSheetwrite({ addons: [xlsxAddon()] });
    const store = SheetwriteStore.fromSnapshot(book([sheet("s", "Sheet1", [[formula("=RAND()")]])]));
    const shown = store.getCell({ sheet: "s", row: 0, col: 0 }).resolved;
    const parts = unzipSync(await toXlsxWorkbook(store));
    const saved = strFromU8(parts["xl/worksheets/sheet1.xml"]).split("<v>")[1]?.split("<")[0];
    process.stdout.write(JSON.stringify({ shown, saved: Number(saved) }));
  `;

  const { shown, saved } = (await run_without_codec(script)) as { shown: number; saved: number };
  expect(shown).toBeGreaterThan(0);
  expect(saved).toBe(shown);
});
