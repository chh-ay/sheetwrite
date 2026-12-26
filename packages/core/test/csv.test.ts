import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import { openCsv, previewCsv } from "../src/csv/read-csv.js";
import { exportCsv } from "../src/csv/write-csv.js";
import { releaseEngineMemory } from "../src/engine-memory.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellScalar, CsvReadOptions, CsvExportOptions, DocumentOp } from "../src/types.js";

beforeAll(() => initSheetwrite());

/** Every cell's resolved value, row by row. */
function values(store: SheetwriteStore): CellScalar[][] {
  const { id, rowCount: row_count, columns } = store.getWorkbook().sheets[0]!;
  return Array.from({ length: row_count }, (_, row) =>
    columns.map((_, col) => store.getCell({ sheet: id, row, col }).resolved),
  );
}

const fixture = (name: string): Blob =>
  Bun.file(new URL(`./fixtures/csv/${name}`, import.meta.url)) as unknown as Blob;

/** A sheet "Data" that holds `rows`. */
function store_of(rows: readonly (readonly CellScalar[])[]): SheetwriteStore {
  const store = new SheetwriteStore({
    activeSheet: "s",
    sheets: [
      {
        id: "s",
        name: "Data",
        rowCount: rows.length,
        columns: rows[0]!.map((_, index) => ({
          key: `c${index}`,
          header: `Column ${index}`,
          width: 80,
        })),
      },
    ],
  });

  const patches: DocumentOp[] = rows.flatMap((row, at_row) =>
    row.flatMap((value, col) =>
      value === null
        ? []
        : [
            {
              op: "set",
              addr: { sheet: "s", row: at_row, col },
              value: { kind: "literal", value },
            } satisfies DocumentOp,
          ],
    ),
  );
  store.applyTransaction({ patches });
  return store;
}

async function read(source: string, options?: CsvReadOptions): Promise<CellScalar[][]> {
  const { workbook } = await openCsv(source, options);
  using store = workbook;
  return values(store);
}

/** A stream that gives `bytes` in pieces of `size`. */
function in_pieces(bytes: Uint8Array, size: number): ReadableStream<Uint8Array> {
  let start = 0;
  return new ReadableStream({
    pull(controller) {
      if (start >= bytes.length) return controller.close();
      controller.enqueue(bytes.subarray(start, start + size));
      start += size;
    },
  });
}

describe("openCsv", () => {
  it("keeps identifiers and long digits, and converts numbers, dates and booleans", async () => {
    const text =
      "id,amount,day,paid\n00123,12.5,2024-01-02,TRUE\n1234567890123456,-3,2024-02-03,FALSE\n";
    expect(await read(text)).toEqual([
      ["id", "amount", "day", "paid"],
      ["00123", 12.5, 45293, true],
      ["1234567890123456", -3, 45325, false],
    ]);
  });

  it("reads a semicolon file in the given locale and shows dates in it", async () => {
    const { workbook, readReport: read_report } = await openCsv(
      "Tag;Preis\r\n31.12.2024;1.234,5\r\n",
      {
        locale: "de-DE",
      },
    );

    using store = workbook;
    expect(read_report.delimiter).toBe(";");
    expect(values(store)[1]).toEqual([45657, 1234.5]);
    expect(read_report.columns[0]).toMatchObject({
      typeBelowFirstRow: "date",
      numberFormat: "dd.mm.yyyy",
    });
  });

  it("names the cell of each problem in the sheet, also when a column is left out", async () => {
    const { workbook, problems } = await openCsv("a,b,c\n1,2,3\n1,2,x\n1,2,y\n", {
      columnRules: ["auto", "skip", "number"],
      sheetName: "My data",
    });

    using store = workbook;
    expect(values(store)[2]).toEqual([1, "x"]);
    expect(problems).toHaveLength(1);
    expect(problems[0]).toMatchObject({ code: "not-converted", at: "'My data'!B3", count: 2 });
  });

  it("reads the same cells however the stream cuts the bytes", async () => {
    const text = '\ufeffid;text\r\n1;"line 1\r\nline ""2"" 😀"\r\n2;Zürich\r\n';
    const whole = await read(text);
    for (const size of [1, 2, 3, 7]) {
      const { workbook } = await openCsv(in_pieces(new TextEncoder().encode(text), size));
      using store = workbook;
      expect(values(store)).toEqual(whole);
    }

    expect(whole[1]).toEqual([1, 'line 1\r\nline "2" 😀']);
  });

  it("refuses an option that it does not know", async () => {
    const refused = openCsv("a", { fieldConversion: "excel" as "likeExcel" });
    await expect(refused).rejects.toMatchObject({
      code: "invalid-argument",
      context: { option: "fieldConversion" },
    });
  });

  it("refuses what is no source instead of opening an empty file", async () => {
    for (const source of [new Response("a,b"), 5, null] as unknown as string[]) {
      await expect(openCsv(source)).rejects.toMatchObject({ code: "invalid-argument" });
    }
  });

  it("names a sheet after its file, within Excel's rules", async () => {
    const { workbook } = await openCsv(
      new File(["a"], "sales [2024] of every region and shop.csv"),
    );
    using store = workbook;
    expect(store.getWorkbook().sheets[0]!.name).toBe("sales  2024  of every region an");
  });

  it("fails at the cell that passes a limit, and names the limit", async () => {
    const failure = openCsv("a\nb\nc\n", { limits: { maxRows: 2 } });
    await expect(failure).rejects.toMatchObject({
      code: "resource-limit",
      context: { resource: "maxRows", limit: 2, at: "A3" },
    });

    // The third row makes the sheet three columns wide, which is nine cells.
    const too_wide = openCsv("a\nb\nc,d,e\n", { limits: { maxCells: 8 } });
    await expect(too_wide).rejects.toMatchObject({
      code: "resource-limit",
      context: { resource: "maxCells", limit: 8, at: "A3", rowsThatFit: 2 },
    });
  });

  it("warns that a file with zero bytes may not be text, and where", async () => {
    const file = new Blob(["PK,1\n", new Uint8Array([3, 4, 20, 0, 0]), ",2\n"]);
    const { workbook, problems } = await openCsv(file, { sheetName: "Data" });
    using _store = workbook;
    expect(problems).toMatchObject([{ code: "binary-data", severity: "warning", at: "Data!A2" }]);

    const preview = await previewCsv(file);
    expect(preview.problems.map(({ code }) => code)).toEqual(["binary-data"]);
  });

  it("leaves out rows past the limit when asked, and says so", async () => {
    const options = { limits: { maxRows: 2 }, rowsPastLimit: "leaveOut" } as const;
    const cut = await openCsv("a\nb\nc\n", { ...options, sheetName: "Cut" });
    using store = cut.workbook;
    expect(store.getWorkbook().sheets[0]!.rowCount).toBe(2);
    expect(cut.problems).toMatchObject([{ code: "rows-left-out", at: "Cut!A2" }]);

    const whole = await openCsv("a\nb\n", options);
    using fits = whole.workbook;
    expect([fits.getWorkbook().sheets[0]!.rowCount, whole.problems]).toEqual([2, []]);
  });

  it("ends a read of a stalled stream when it is aborted, and holds no engine memory", async () => {
    const abort = new AbortController();
    let is_canceled = false;
    let pulls = 0;
    // Without a queue, a pull comes only while the reader waits.
    const stalled = new ReadableStream<Uint8Array>(
      {
        pull(controller) {
          pulls += 1;
          if (pulls === 1) controller.enqueue(new TextEncoder().encode("a,b\n"));
          else abort.abort(new Error("stopped"));
        },
        cancel: () => {
          is_canceled = true;
        },
      },
      { highWaterMark: 0 },
    );
    const opening = openCsv(stalled, { signal: abort.signal });
    await expect(opening).rejects.toThrow("stopped");
    expect(is_canceled).toBe(true);
    await releaseEngineMemory();
  });
});

/** Files written by Excel 16 and by the CSV exports of PostgreSQL 19, DuckDB 2 and SQLite 3.54. */
describe("files of other programs", () => {
  it.each([
    ["excel.csv", { delimiter: ",", encoding: "windows-1252", encodingFrom: "guessed" }, "??"],
    ["excel-utf8.csv", { delimiter: ",", encodingFrom: "byte-order-mark" }, "日本"],
    ["excel-unicode-text.txt", { delimiter: "\t", encoding: "utf-16le" }, "日本"],
  ])("reads %s as Excel opens it again", async (name, expected, japanese) => {
    const { workbook, readReport: read_report } = await openCsv(fixture(name), {
      fieldConversion: "likeExcel",
    });

    using store = workbook;
    expect(read_report).toMatchObject(expected);
    const rows = values(store);
    const of = (kind: string): CellScalar[] =>
      rows.filter(([first]) => first === kind).map((row) => row[1]!);

    expect(rows.slice(1, 13).map((row) => row[1]!)).toEqual([
      1234.5678, 1234.57, 0.13, -4.5, 1234.5, 45_293, 45_293.5, 45_293, 0.75, 1.5e20, 1.23457e20,
      1_234_567_890_123_460,
    ]);
    expect(of("text").slice(0, 10)).toEqual([
      2,
      1,
      -1,
      "@a",
      "'q",
      123,
      "a,b",
      "a;b",
      "a\tb",
      "a\nb",
    ]);
    expect(of("text")).toContain('say "hi"');
    expect(of("text")).toContain("näme");
    expect(of("text")).toContain(japanese);
    expect(of("formula")).toEqual([2, null, "#DIV/0!", "#N/A", true, "xy", 45_293]);
    expect(rows.at(-1)).toEqual(["last", null, null, "hidden column", null]);
  });

  /** The table in every database export; `yes` and `no` are how it writes a boolean. */
  const table = (yes: CellScalar, no: CellScalar, empty: CellScalar): CellScalar[][] => [
    [1, "00123", 1234.5, 45_293, yes, "plain"],
    [2, "1234567890123456", -0.25, 36_525, no, "a,b;c"],
    [3, empty, null, null, null, 'say "hi"'],
    [4, null, 1e20, 45_351, yes, "line 1\nline 2"],
    [5, "=1+1", 0.1, 45_293, no, "né 日本 😀"],
  ];
  const NAMES = ["id", "code", "amount", "day", "ok", "note"];

  it.each([
    ["postgres.csv", [NAMES, ...table("t", "f", "")]],
    // Every value is quoted, so the quotes of `""` have no meaning either.
    ["postgres-quoted.csv", [NAMES, ...table("t", "f", null)]],
    ["duckdb.csv", [NAMES, ...table(true, false, "")]],
    ["sqlite.csv", table(1, 0, "")],
    ["sqlite.tsv", table(1, 0, "")],
  ])("reads every value of %s", async (name, expected) => {
    const { workbook, problems } = await openCsv(fixture(name));
    using store = workbook;
    expect(values(store)).toEqual(expected);
    expect(problems).toEqual([]);
  });
});

/** The text of each file that `run` downloads from a grid in its host. */
async function downloads(run: (host: HTMLElement) => Promise<void>): Promise<string[]> {
  const restore = installCanvasTestStubs();
  const files: Blob[] = [];
  const create = spyOn(URL, "createObjectURL").mockImplementation((file) => {
    files.push(file as Blob);
    return "blob:test";
  });

  const host = document.createElement("div");
  document.body.append(host);
  try {
    await run(host);
    return await Promise.all(files.map(async (file) => (await file.text()).replace("\ufeff", "")));
  } finally {
    create.mockRestore();
    host.remove();
    restore();
  }
}

describe("a grid of an opened file", () => {
  it("shows the file's cells and leaves the workbook to its owner", async () => {
    const restore = installCanvasTestStubs();
    const host = document.createElement("div");
    document.body.append(host);
    try {
      const { workbook } = await openCsv("name,n\nAda,1\n");
      using store = workbook;
      const grid = buildGrid(host, { workbook });
      expect(grid.store.getCell({ sheet: "sheet-1", row: 1, col: 0 }).resolved).toBe("Ada");
      grid.destroy();
      expect(values(store)[1]).toEqual(["Ada", 1]);
    } finally {
      host.remove();
      restore();
    }
  });

  it("downloads column names only where the grid shows them", async () => {
    using store = store_of([["Ada", 1]]);
    const texts = await downloads(async (host) => {
      for (const presentation of ["data-grid", "spreadsheet"] as const) {
        const grid = buildGrid(host, { workbook: store, presentation });
        await grid.downloadCsv("people.csv");
        grid.destroy();
      }
    });
    expect(texts).toEqual(["Column 0,Column 1\r\nAda,1\r\n", "Ada,1\r\n"]);
  });

  it("names the columns that the scope writes", async () => {
    using store = store_of([["Ada", 1, "x"]]);
    const texts = await downloads(async (host) => {
      const grid = buildGrid(host, { workbook: store, presentation: "data-grid" });
      grid.hideColumns([1]);
      await grid.downloadCsv("people.csv");
      await grid.downloadCsv("people.csv", { scope: "allUsedCells", headerRow: undefined });
      grid.destroy();
    });
    expect(texts).toEqual([
      "Column 0,Column 2\r\nAda,x\r\n",
      "Column 0,Column 1,Column 2\r\nAda,1,x\r\n",
    ]);
  });

  it("downloads nothing once the caller's signal is aborted", async () => {
    using store = store_of([["Ada", 1]]);
    const reason = new Error("not any more");
    const texts = await downloads(async (host) => {
      const grid = buildGrid(host, { workbook: store });
      const download = grid.downloadCsv("people.csv", { signal: AbortSignal.abort(reason) });
      await expect(download).rejects.toBe(reason);
      grid.destroy();
    });
    expect(texts).toEqual([]);
  });
});

describe("previewCsv", () => {
  it("shows the first rows as written and stops reading a long file", async () => {
    const line = new TextEncoder().encode("00123;1,5\n".repeat(1000));
    let pulls = 0;
    const endless = new ReadableStream<Uint8Array>({
      pull(controller) {
        pulls += 1;
        controller.enqueue(line);
      },
    });

    const preview = await previewCsv(endless, { maxPreviewRows: 3, locale: "de-DE" });
    expect(preview.rawRows).toEqual([
      ["00123", "1,5"],
      ["00123", "1,5"],
      ["00123", "1,5"],
    ]);
    expect(preview).toMatchObject({ delimiter: ";", encoding: "utf-8", readWholeFile: false });
    expect(preview.columns.map((column) => column.typeBelowFirstRow)).toEqual(["text", "number"]);
    expect(pulls).toBeLessThan(100);
  });
});

describe("exportCsv", () => {
  const TRICKY: CellScalar[] = [
    null,
    "",
    "plain",
    "00123",
    "1234567890123456",
    "TRUE",
    "2024-01-02",
    "12.5",
    "1,234.50",
    " 5 ",
    "a,b;c\td|e",
    'say "hi"',
    '"',
    "line 1\r\nline 2",
    "line 1\nline 2",
    "\r",
    "😀 Zürich",
    "=1+1",
    "-3",
    "@name",
    "'quoted",
    "#N/A",
    "x".repeat(40_000),
    true,
    false,
    0,
    -3,
    0.1 + 0.2,
    1e300,
    5e-324,
    123_456_789_012_345_680,
  ];

  it("writes a file that reads back as the same values and types", async () => {
    // A fixed linear congruential generator keeps the sheets the same on every run.
    let state = 7;
    const pick = (): CellScalar => {
      state = (state * 1_103_515_245 + 12_345) % 2_147_483_648;
      return TRICKY[state % TRICKY.length]!;
    };

    const variants: CsvExportOptions[] = [
      {},
      { delimiter: "\t", lineEnd: "lf" },
      { delimiter: ";", encoding: "utf-16le" },
      { delimiter: "|", byteOrderMark: false },
    ];
    for (let round = 0; round < 40; round++) {
      const rows = Array.from({ length: 12 }, () => Array.from({ length: 5 }, pick));
      // Blank cells at the end are not in the file.
      rows[11] = ["end", 1, 2, 3, "end"];
      using store = store_of(rows);
      const options = variants[round % variants.length]!;
      const { stream } = exportCsv(store, options);
      const { workbook } = await openCsv(stream, {
        delimiter: options.delimiter ?? ",",
        quotedFieldConversion: "keepText",
      });

      using reopened = workbook;
      expect(values(reopened)).toEqual(rows);
    }
  });

  it("writes the view, and says what it left out", async () => {
    using store = store_of([
      ["name", "n"],
      ["b", 2],
      ["hidden", 9],
      ["a", 1],
    ]);
    store.hideRows("s", [2]);
    const file = exportCsv(store);
    expect(await file.readAllText()).toBe("name,n\r\nb,2\r\na,1\r\n");
    expect(await file.reportAfterRead).toMatchObject({
      dataRowCount: 3,
      omittedByView: { rowCount: 1, columnCount: 0 },
    });

    expect(await exportCsv(store, { scope: "allUsedCells" }).readAllText()).toContain("hidden,9");
  });

  it("gives its text where streams cannot be iterated, as in Safari 18", async () => {
    using store = store_of([["é", 1]]);
    const prototype = ReadableStream.prototype;
    const iterate = Object.getOwnPropertyDescriptor(prototype, Symbol.asyncIterator)!;
    Reflect.deleteProperty(prototype, Symbol.asyncIterator);
    try {
      expect(await exportCsv(store).readAllText()).toBe("é,1\r\n");
    } finally {
      Object.defineProperty(prototype, Symbol.asyncIterator, iterate);
    }
  });

  it("writes text that starts like a formula as it is, names its cell, and escapes it on request", async () => {
    using store = store_of([
      ["x", "ok"],
      ["y", "=1+1"],
    ]);
    const options: CsvExportOptions = {
      headerRow: ["B"],
      scope: { range: { sheet: "s", start: { row: 1, col: 1 }, end: { row: 1, col: 1 } } },
    };

    const file = exportCsv(store, options);
    expect(await file.readAllText()).toBe('B\r\n"=1+1"\r\n');
    const prefixed = exportCsv(store, { ...options, prefixFormulaLikeText: true });
    expect(await prefixed.readAllText()).toBe("B\r\n'=1+1\r\n");
    const { problems } = await file.reportAfterRead;
    expect(problems).toMatchObject([{ code: "formula-like-text", at: "Data!B2" }]);
  });

  it("lists the texts that a spreadsheet may run, not numbers, and every text it escaped", async () => {
    using store = store_of([
      ["=1+1", -5],
      ["\ttab", "+49 30"],
    ]);
    const reported = async (options?: CsvExportOptions) => {
      const file = exportCsv(store, options);
      await file.readAllText();
      return (await file.reportAfterRead).problems;
    };

    expect(await reported()).toMatchObject([
      { at: "Data!A1", count: 2, places: ["Data!A1", "Data!B2"] },
    ]);
    expect(await reported({ prefixFormulaLikeText: true })).toMatchObject([
      { count: 3, places: ["Data!A1", "Data!A2", "Data!B2"] },
    ]);
  });

  it("fails instead of mixing old and new cells when the workbook changes midway", async () => {
    using store = store_of(Array.from({ length: 200 }, () => ["x".repeat(1000)]));
    const file = exportCsv(store);
    const reader = file.stream.getReader();
    expect((await reader.read()).done).toBe(false);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s", row: 199, col: 0 },
          value: { kind: "literal", value: "new" },
        },
      ],
    });

    await expect(reader.read()).rejects.toMatchObject({ code: "export-failed", retryable: true });
    await expect(file.reportAfterRead).rejects.toMatchObject({ code: "export-failed" });
  });
});
