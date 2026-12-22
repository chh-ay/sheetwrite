import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import { openCsv, previewCsv } from "../src/csv/read-csv.js";
import { exportCsv } from "../src/csv/write-csv.js";
import { releaseEngineMemory } from "../src/engine-memory.js";
import { createGrid, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellScalar, CsvReadOptions, CsvWriteOptions, DocumentOp } from "../src/types.js";

beforeAll(() => initSheetwrite());

/** Every cell's resolved value, row by row. */
function values(store: SheetwriteStore): CellScalar[][] {
  const { id, rowCount, columns } = store.getWorkbook().sheets[0]!;
  return Array.from({ length: rowCount }, (_, row) =>
    columns.map((_, col) => store.getCell({ sheet: id, row, col }).resolved),
  );
}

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
          type: "general",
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
    const { workbook, csv } = await openCsv("Tag;Preis\r\n31.12.2024;1.234,5\r\n", {
      locale: "de-DE",
    });
    using store = workbook;
    expect(csv.delimiter).toBe(";");
    expect(values(store)[1]).toEqual([45657, 1234.5]);
    expect(csv.columns[0]).toMatchObject({ type: "date", numberFormat: "dd.mm.yyyy" });
  });

  it("names the cell of each problem in the sheet, also when a column is left out", async () => {
    const { workbook, problems } = await openCsv("a,b,c\n1,2,3\n1,2,x\n1,2,y\n", {
      columns: ["auto", "skip", "number"],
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

describe("a grid of an opened file", () => {
  it("shows the file's cells and leaves the workbook to its owner", async () => {
    const restore = installCanvasTestStubs();
    const host = document.createElement("div");
    document.body.append(host);
    try {
      const { workbook } = await openCsv("name,n\nAda,1\n");
      using store = workbook;
      const grid = createGrid(host, { workbook });
      expect(grid.store.getCell({ sheet: "sheet-1", row: 1, col: 0 }).resolved).toBe("Ada");
      grid.destroy();
      expect(values(store)[1]).toEqual(["Ada", 1]);
    } finally {
      host.remove();
      restore();
    }
  });

  it("downloads column names only where the grid shows them", async () => {
    const restore = installCanvasTestStubs();
    const files: Blob[] = [];
    const create = spyOn(URL, "createObjectURL").mockImplementation((file) => {
      files.push(file as Blob);
      return "blob:test";
    });
    const host = document.createElement("div");
    document.body.append(host);
    try {
      using store = store_of([["Ada", 1]]);
      for (const presentation of ["data-grid", "spreadsheet"] as const) {
        const grid = createGrid(host, { workbook: store, presentation });
        await grid.exportCsv("people.csv");
        grid.destroy();
      }
      const texts = await Promise.all(
        files.map(async (file) => (await file.text()).replace("\ufeff", "")),
      );
      expect(texts).toEqual(["Column 0,Column 1\r\nAda,1\r\n", "Ada,1\r\n"]);
    } finally {
      create.mockRestore();
      host.remove();
      restore();
    }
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
    const preview = await previewCsv(endless, { rows: 3, locale: "de-DE" });
    expect(preview.rows).toEqual([
      ["00123", "1,5"],
      ["00123", "1,5"],
      ["00123", "1,5"],
    ]);
    expect(preview).toMatchObject({ delimiter: ";", encoding: "utf-8", isWhole: false });
    expect(preview.columns.map((column) => column.type)).toEqual(["text", "number"]);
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
    const variants: CsvWriteOptions[] = [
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
      const options = { ...variants[round % variants.length], escapeFormulas: false };
      const { stream } = exportCsv(store, options);
      const { workbook } = await openCsv(stream, { delimiter: options.delimiter ?? "," });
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
    expect(await file.text()).toBe("name,n\r\nb,2\r\na,1\r\n");
    expect(await file.report).toMatchObject({ rows: 3, leftOut: { rows: 1, columns: 0 } });
    expect(await exportCsv(store, { rows: "all" }).text()).toContain("hidden,9");
  });

  it("gives its text where streams cannot be iterated, as in Safari 18", async () => {
    using store = store_of([["é", 1]]);
    const prototype = ReadableStream.prototype;
    const iterate = Object.getOwnPropertyDescriptor(prototype, Symbol.asyncIterator)!;
    Reflect.deleteProperty(prototype, Symbol.asyncIterator);
    try {
      expect(await exportCsv(store).text()).toBe("é,1\r\n");
    } finally {
      Object.defineProperty(prototype, Symbol.asyncIterator, iterate);
    }
  });

  it("names the cell of text that starts like a formula, not its place in the file", async () => {
    using store = store_of([
      ["x", "ok"],
      ["y", "=1+1"],
    ]);
    const file = exportCsv(store, {
      header: ["B"],
      range: { sheet: "s", start: { row: 1, col: 1 }, end: { row: 1, col: 1 } },
    });
    expect(await file.text()).toBe("B\r\n'=1+1\r\n");
    const { problems } = await file.report;
    expect(problems).toMatchObject([{ code: "formula-like-text", at: "Data!B2" }]);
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
    await expect(file.report).rejects.toMatchObject({ code: "export-failed" });
  });
});
