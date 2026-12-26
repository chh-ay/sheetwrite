// Opens each workbook as the grid does, saves it, and opens it again. Writes one line of JSON for
// each file: its names, tables, header texts and problems, before and after.
// `bun probe/compare-workbooks.ts FOLDER RESULT`. Two builds give two results, for `diff`.
import { appendFileSync, readdirSync, writeFileSync } from "node:fs";

const FILES_AT_ONCE = 40;
const MILLISECONDS_MAX = 240_000;

const [folder = "", result = "", ...files] = process.argv.slice(2);

type Cell = { rowOffset: number; colOffset: number; value: unknown };
type Block = { startRow: number; startCol: number; cells: Cell[] };
type Sheet = {
  name: string;
  rowCount: number;
  columns: { key: string }[];
  cells: Block[];
  tables?: { headerRow: boolean; range: { start: Place; end: Place } }[];
};
type Place = { row: number; col: number };

const said = (error: unknown) => (error instanceof Error ? error.message : String(error)).slice(0, 300);

function described(snapshot: { workbook: { namedRanges?: unknown[] }; sheets: Sheet[] }) {
  return {
    names: snapshot.workbook.namedRanges ?? [],
    sheets: snapshot.sheets.map((sheet) => {
      const cells = new Map<string, unknown>();
      let formulas = 0;
      for (const { startRow, startCol, cells: own } of sheet.cells) {
        for (const { rowOffset, colOffset, value } of own) {
          cells.set(`${startRow + rowOffset},${startCol + colOffset}`, value);
          if ((value as { kind?: string }).kind === "formula") formulas++;
        }
      }
      const headers = (sheet.tables ?? []).map(({ headerRow, range: { start, end } }) => {
        if (!headerRow) return null;
        const texts: unknown[] = [];
        for (let col = start.col; col <= end.col; col++) {
          texts.push(cells.get(`${start.row},${col}`) ?? null);
        }
        return texts;
      });
      return {
        name: sheet.name,
        size: [sheet.rowCount, sheet.columns.length],
        cells: cells.size,
        formulas,
        all: Bun.hash(JSON.stringify([...cells].sort(([one], [other]) => (one < other ? -1 : 1)))).toString(36),
        tables: sheet.tables ?? [],
        headers,
      };
    }),
  };
}

async function compare(names: readonly string[]) {
  const core = await import("../packages/core/dist/index.js");
  const { xlsxAddon } = await import("../packages/xlsx/dist/index.js");
  await core.initSheetwrite({ addons: [xlsxAddon()] });

  const open = async (bytes: Uint8Array) => {
    const problems: unknown[] = [];
    const onWarning = ({ code, message }: { code: string; message: string }) => problems.push([code, message]);
    const read = await core.fromXlsxWorkbook(bytes, { onWarning });
    const store = core.SheetwriteStore.fromSnapshot(read);
    const snapshot = store.exportSnapshot();
    store.dispose();
    return { snapshot, told: { ...described(snapshot as never), problems } };
  };
  for (const name of names) {
    const line: Record<string, unknown> = { name };
    try {
      const first = await open(new Uint8Array(await Bun.file(`${folder}/${name}`).arrayBuffer()));
      line.opened = first.told;
      const saved = await core.toXlsxWorkbook(first.snapshot);
      const again = saved instanceof Uint8Array ? saved : new Uint8Array(await new Response(saved as never).arrayBuffer());
      line.again = (await open(again)).told;
    } catch (error) {
      line.failed = said(error);
    }
    appendFileSync(result, `${JSON.stringify(line)}\n`);
  }
}

function run(names: readonly string[]) {
  const command = [process.execPath, import.meta.path, folder, result, ...names];
  const { exitCode } = Bun.spawnSync(command, { stdout: "ignore", stderr: "ignore", timeout: MILLISECONDS_MAX });
  return exitCode === 0;
}

if (files.length > 0) {
  await compare(files);
} else {
  writeFileSync(result, "");
  const all = readdirSync(folder).sort();
  for (let at = 0; at < all.length; at += FILES_AT_ONCE) {
    const part = all.slice(at, at + FILES_AT_ONCE);
    if (run(part)) continue;

    const done = new Set((await Bun.file(result).text()).split("\n").map((line) => line && JSON.parse(line).name));
    for (const name of part.filter((other) => !done.has(other))) {
      if (!run([name])) appendFileSync(result, `${JSON.stringify({ name, failed: "the process ended" })}\n`);
    }
  }
  const lines = (await Bun.file(result).text()).trim().split("\n");
  const failed = lines.filter((line) => JSON.parse(line).failed !== undefined).length;
  console.log(`${lines.length} files, ${failed} failed`);
}
