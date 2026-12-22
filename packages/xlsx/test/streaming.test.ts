import { heapStats } from "bun:jsc";
import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import {
  type CellValue,
  fromXlsxWorkbook,
  fromXlsxWorkbookFile,
  initSheetwrite,
  SheetwriteStore,
  toXlsxTable,
  toXlsxTableStream,
  toXlsxWorkbook,
  toXlsxWorkbookStream,
  type Workbook,
} from "@sheetwrite/core";
import { colToA1 } from "@sheetwrite/core/codec";
import { deflateSync, strToU8, unzipSync, Zip, ZipDeflate, type ZipInputFile } from "fflate";

import { xlsxAddon } from "../src/index.js";
import { createCodecContext } from "../src/resources.js";
import { sheetwriteWorkbookBackend } from "../src/workbook.js";
import { storedEntryFromBytes, validateStoredEntry, writeZip, ZipReader } from "../src/zip.js";
import { FIXED_ZIP_TIME, rawXlsx, rawZip, worksheet } from "./raw-opc.js";
import { book, cellsOf, patchEntries, sheet, sheetAt } from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const large_snapshot = (rows: number) =>
  book([
    sheet(
      "s",
      "Data",
      Array.from({ length: rows }, (_, row) => [`text-${row}-${Math.sin(row)}`, row]),
    ),
  ]);

/** A store over one table sheet of `row_count` rows holding `columns`. */
function table_store(
  row_count: number,
  columns: Record<string, (string | number)[]>,
  extra: Partial<Workbook["sheets"][number]> = {},
) {
  const workbook: Workbook = {
    activeSheet: "s",
    sheets: [
      {
        id: "s",
        name: "Table",
        rowCount: row_count,
        columns: Object.keys(columns).map((key) => ({
          key,
          header: key.toUpperCase(),
          width: 80,
          type: "text",
        })),
        ...extra,
      },
    ],
  };
  return new SheetwriteStore(workbook, { rowCount: row_count, columns });
}

async function collect(stream: ReadableStream<Uint8Array>): Promise<Uint8Array[]> {
  const chunks: Uint8Array[] = [];
  const reader = stream.getReader();
  for (let next = await reader.read(); !next.done; next = await reader.read())
    chunks.push(next.value);
  return chunks;
}

const failure_of = (stream: ReadableStream<Uint8Array>) =>
  collect(stream).then(
    () => {
      throw new Error("expected the stream to fail");
    },
    (error: unknown) => error,
  );

/** Stored entries reach the worksheet reader in 8 KiB inflater chunks. */
const CHUNK_BYTES = 8 * 1024;
const stored_workbook = (sheet_xml: string) =>
  new Blob([new Uint8Array(rawXlsx({ sheets: [{ xml: sheet_xml }], compressionLevel: 0 }))]);

/** A snapshot cell and its value object: the representation import must return. */
const OUTPUT_OBJECTS_PER_CELL = 2;
const PER_CELL_SLACK = 0.25;
const FIXED_OBJECT_SLACK = 20_000;

function live_objects(): number {
  Bun.gc(true);
  return heapStats().objectCount;
}

describe("XLSX streaming", () => {
  it("emits bounded workbook chunks with the same entries as the buffered export", async () => {
    const source = large_snapshot(20_000);
    const chunks = await collect(toXlsxWorkbookStream(source));
    expect(chunks.length).toBeGreaterThan(2);
    expect(Math.max(...chunks.map((chunk) => chunk.byteLength))).toBeLessThanOrEqual(64 * 1024);
    // Streams emit worksheets before the parts that depend on them, so compare entries, not order.
    expect(unzipSync(Buffer.concat(chunks))).toEqual(unzipSync(await toXlsxWorkbook(source)));
  });

  it("stops producing on cancel and surfaces output ceilings as stream errors", async () => {
    const row_count = 50_000;
    const store = table_store(row_count, {
      a: Array.from({ length: row_count }, (_, row) => `value-${row}-${Math.sin(row)}`),
    });
    let window_reads = 0;
    const read_window = store.getVisibleWindow.bind(store);
    store.getVisibleWindow = ((sheet_id, rows, columns) => {
      window_reads++;
      return read_window(sheet_id, rows, columns);
    }) as typeof store.getVisibleWindow;
    const reader = toXlsxTableStream(store.getWorkbook(), store).getReader();
    expect((await reader.read()).done).toBe(false);
    await reader.cancel();
    const reads_at_cancel = window_reads;
    expect(await reader.read()).toEqual({ done: true, value: undefined });
    expect(window_reads).toBe(reads_at_cancel);
    expect(reads_at_cancel).toBeLessThan(Math.ceil(row_count / 4096));
    store.dispose();
    expect(
      await failure_of(
        toXlsxWorkbookStream(large_snapshot(2_000), { resourceLimits: { maxOutputBytes: 1024 } }),
      ),
    ).toMatchObject({ code: "xlsx-resource-limit" });
    const controller = new AbortController();
    controller.abort(new Error("cancelled workbook stream"));
    expect(
      await failure_of(toXlsxWorkbookStream(large_snapshot(10), { signal: controller.signal })),
    ).toBe(controller.signal.reason);
  });

  it("streams the store-backed table export with the same entries as the buffered export", async () => {
    const row_count = 10_000;
    const store = table_store(
      row_count,
      {
        a: Array.from({ length: row_count }, (_, row) => `r${row}`),
        b: Array.from({ length: row_count }, (_, row) => row),
      },
      { merges: [{ r0: 0, c0: 0, r1: 1, c1: 1 }] },
    );
    const streamed = Buffer.concat(await collect(toXlsxTableStream(store.getWorkbook(), store)));
    expect(unzipSync(streamed)).toEqual(unzipSync(await toXlsxTable(store.getWorkbook(), store)));
    const imported = sheetAt(await fromXlsxWorkbook(streamed));
    expect(imported.merges).toEqual([{ r0: 1, c0: 0, r1: 2, c1: 1 }]);
    expect(imported.rowCount).toBe(row_count + 1);
    store.dispose();
  });

  it("fails instead of mixing table states when the store changes mid-stream", async () => {
    const row_count = 20_000;
    const store = table_store(row_count, {
      a: Array.from({ length: row_count }, (_, row) => `value-${row}-${Math.sin(row)}`),
    });
    const reader = toXlsxTableStream(store.getWorkbook(), store).getReader();
    await reader.read();
    store.applyTransaction({ patches: [{ op: "addRows", sheet: "s", at: 0, count: 1 }] });
    const failure = await (async () => {
      while (!(await reader.read()).done);
    })().then(
      () => undefined,
      (error: unknown) => error,
    );
    expect(failure).toMatchObject({
      code: "export-failed",
      message: expect.stringMatching(/changed during/),
    });
    store.dispose();
  });

  it("imports a seekable Blob with the same result as buffered bytes", async () => {
    const bytes = await toXlsxWorkbook(large_snapshot(500));
    const from_blob = await fromXlsxWorkbookFile(new Blob([new Uint8Array(bytes)]));
    expect(from_blob).toEqual(await fromXlsxWorkbook(bytes));
  });

  // Sweeping the padding before the rows moves the chunk boundary across every byte of the row markup.
  it("imports worksheet rows identically wherever an inflater chunk boundary falls", async () => {
    const row_xml = (row: number) =>
      `<row r="${row}"><c r="A${row}" t="inlineStr"><is><t>x&amp;y&#x1F600;é€😀<![CDATA[<c&>]]>z</t></is></c><!-- é --><c r="B${row}"><f>IF(A${row}="&lt;","&amp;",1)</f></c><c r="C${row}"><v>12.5</v></c></row>`;
    const rows = Array.from({ length: 60 }, (_, index) => 10 + index);
    const unit_bytes = new TextEncoder().encode(row_xml(10)).byteLength;
    const expected = rows.flatMap((row): [number, number, CellValue][] => [
      [row - 1, 0, { kind: "literal", value: "x&y😀é€😀<c&>z" }],
      [row - 1, 1, { kind: "formula", src: `=IF(A${row}="<","&",1)` }],
      [row - 1, 2, { kind: "literal", value: 12.5 }],
    ]);
    for (let pad = 0; pad < unit_bytes; pad++) {
      const xml = worksheet(
        `<!--${"p".repeat(pad)}--><sheetData>${rows.map(row_xml).join("")}</sheetData>`,
      );
      const imported = await fromXlsxWorkbookFile(stored_workbook(xml));
      expect(
        cellsOf(imported).map((cell) => [cell.row, cell.col, cell.value]),
        `padding ${pad}`,
      ).toEqual(expected);
    }
  });

  it("rejects a DTD split across inflater chunks", async () => {
    const declaration = "<!DOCTYPE worksheet>";
    const declaration_offset = worksheet(`<!---->${declaration}`).indexOf(declaration);
    for (let split = 1; split < "<!DOCTYPE".length; split++) {
      const xml = worksheet(
        `<!--${"p".repeat(CHUNK_BYTES - split - declaration_offset)}-->${declaration}<sheetData/>`,
      );
      expect(xml.indexOf("<!DOCTYPE")).toBe(CHUNK_BYTES - split);
      await expect(
        fromXlsxWorkbookFile(stored_workbook(xml)),
        `split ${split}`,
      ).rejects.toMatchObject({
        code: "xlsx-import-failed",
        message: expect.stringMatching(/DTDs and entities are forbidden/),
      });
    }
  });

  it("accepts or rejects a long character reference the same way at every chunk split", async () => {
    for (const [reference, accepted] of [
      [`&#${"0".repeat(27)}65;`, true],
      [`&#${"0".repeat(40)}65;`, false],
    ] as const) {
      const body = `<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>${reference}</t></is></c></row></sheetData>`;
      const offset = worksheet(`<!---->${body}`).indexOf(reference);
      for (const split of [0, 1, Math.floor(reference.length / 2), reference.length - 1]) {
        const xml = worksheet(`<!--${"p".repeat(CHUNK_BYTES - split - offset)}-->${body}`);
        expect(xml.indexOf(reference), `split ${split}`).toBe(CHUNK_BYTES - split);
        const result = fromXlsxWorkbookFile(stored_workbook(xml));
        if (accepted) {
          expect(sheetAt(await result).cells[0]?.cells[0]?.value, `split ${split}`).toEqual({
            kind: "literal",
            value: "A",
          });
        } else {
          await expect(result, `split ${split}`).rejects.toMatchObject({
            code: "xlsx-import-failed",
          });
        }
      }
    }
  });

  it("keeps quoted '>' inside a tag that spans many inflater chunks", async () => {
    const xml = worksheet(
      `<dimension ref="A1" note="${"a>b'".repeat(40_000)}"/><sheetData><row r="1"><c r="A1"><v>7</v></c></row></sheetData>`,
    );
    const imported = await fromXlsxWorkbookFile(stored_workbook(xml));
    expect(sheetAt(imported).cells[0]?.cells.map((cell) => cell.value)).toEqual([
      { kind: "literal", value: 7 },
    ]);
  });

  it("keeps one object representation per cell when the worksheet ends", async () => {
    const row_count = 20_000;
    const columns = ["A", "B", "C", "D"];
    const rows = Array.from(
      { length: row_count },
      (_, row) =>
        `<row r="${row + 1}">${columns.map((column, col) => `<c r="${column}${row + 1}"><v>${row * columns.length + col}</v></c>`).join("")}</row>`,
    ).join("");
    // The warning for an unknown worksheet relationship is sent after the last row is read and
    // before the snapshot is built.
    const bytes = rawXlsx({
      sheets: [
        {
          xml: worksheet(`<sheetData>${rows}</sheetData>`),
          relationships:
            '<Relationship Id="rId1" Type="https://example.com/relationships/probe" Target="../probe.xml"/>',
        },
      ],
      extraFiles: { "xl/probe.xml": "<probe/>" },
    });
    const cells = row_count * columns.length;
    const before = live_objects();
    let at_worksheet_end = 0;
    const imported = await fromXlsxWorkbook(bytes, {
      onWarning: (warning) => {
        if (warning.message.includes("relationship probe")) at_worksheet_end = live_objects();
      },
    });

    expect(sheetAt(imported).cells[0]?.cells).toHaveLength(cells);
    expect(at_worksheet_end).toBeGreaterThan(before);
    // Each output cell is two objects, a cell and its value. A second per-cell
    // record or a retained row tree adds at least one more object per cell.
    expect(at_worksheet_end - before).toBeLessThan(
      cells * (OUTPUT_OBJECTS_PER_CELL + PER_CELL_SLACK) + FIXED_OBJECT_SLACK,
    );
  });
});

const CENTRAL_UNCOMPRESSED_SIZE = 24;
const LOCAL_UNCOMPRESSED_SIZE = 22;
const ZIP64_SENTINEL = 0xffffffff;

describe("ZIP raw entries", () => {
  it("rejects forged retained metadata before emitting archive bytes", async () => {
    const context = createCodecContext("export");
    const data = deflateSync(strToU8("hello"));
    const forged = {
      method: 8 as const,
      crc32: 1,
      compressedSize: data.byteLength,
      uncompressedSize: 5,
      data,
    };
    expect(() => validateStoredEntry(forged, context)).toThrow(/CRC/);
    await expect(
      writeZip([{ name: "x.bin", stored: { ...forged, uncompressedSize: 4 } }], context),
    ).rejects.toThrow(/size/);
  });

  it("reports ZIP64 size sentinels as unsupported and checks declared ratios before any local header", async () => {
    const zip64 = patchEntries(rawZip({ "a.xml": "<a/>" }, 0), ({ view, central }) => {
      view.setUint32(central + CENTRAL_UNCOMPRESSED_SIZE, ZIP64_SENTINEL, true);
    });
    await expect(ZipReader.open(zip64, createCodecContext("import"))).rejects.toThrow(
      "ZIP64 entry is unsupported",
    );

    // The first local header is corrupt, and only a later entry is over the ratio.
    const over_ratio = patchEntries(
      rawZip({ "a.xml": "<a/>", "b.xml": `<b>${"b".repeat(4_096)}</b>` }),
      ({ view, local, index }) => {
        if (index === 0) view.setUint32(local, 0, true);
      },
    );
    await expect(
      ZipReader.open(
        over_ratio,
        createCodecContext("import", { resourceLimits: { maxCompressionRatio: 2 } }),
      ),
    ).rejects.toMatchObject({ resource: "maxCompressionRatio" });
  });
});

/** A ZIP with one deflate entry `a.xml` whose compressed bytes are `payload`, declared as `content`. */
function deflate_entry_zip(payload: Uint8Array<ArrayBuffer>, content: Uint8Array): Uint8Array {
  const chunks: Uint8Array[] = [];
  const archive = new Zip((error, chunk) => {
    if (error) throw error;
    chunks.push(chunk);
  });
  const file: ZipInputFile = {
    filename: "a.xml",
    compression: 8,
    size: content.length,
    crc: Bun.hash.crc32(content),
    mtime: FIXED_ZIP_TIME,
  };
  archive.add(file);
  file.ondata?.(null, payload, true);
  archive.end();
  return new Uint8Array(Buffer.concat(chunks));
}

async function read_entry(archive: Uint8Array): Promise<Uint8Array> {
  return (await ZipReader.open(archive, createCodecContext("import"))).read("a.xml");
}

describe("ZIP inflate", () => {
  // Many codec input slices, so zlib produces output before it fails.
  const content = strToU8(letters(300_000));
  const stream = deflateSync(content);

  it("inflates deflate entries with the runtime DecompressionStream", async () => {
    const runtime = globalThis.DecompressionStream;
    const formats: string[] = [];
    globalThis.DecompressionStream = class extends runtime {
      constructor(format: CompressionFormat) {
        formats.push(format);
        super(format);
      }
    };
    try {
      expect(await read_entry(deflate_entry_zip(stream, content))).toEqual(content);
    } finally {
      globalThis.DecompressionStream = runtime;
    }
    expect(formats).toContain("deflate-raw");
  });

  it("accepts and rejects deflate streams as fflate does", async () => {
    // zlib rejects bytes after the final block; fflate ignores them.
    const trailing = new Uint8Array(stream.length + 3);
    trailing.set(stream);
    trailing.set([1, 2, 3], stream.length);
    expect(await read_entry(deflate_entry_zip(trailing, content))).toEqual(content);
    // An empty payload is no valid deflate stream, but fflate reads it as no bytes.
    const empty = new Uint8Array(0);
    expect(await read_entry(deflate_entry_zip(empty, empty))).toEqual(empty);
    await expect(read_entry(deflate_entry_zip(stream.subarray(0, -16), content))).rejects.toThrow(
      "Sheetwrite: invalid XLSX ZIP: deflate stream for a.xml is corrupt",
    );
  });

  it("computes the zlib CRC-32 at every tail length", () => {
    for (let length = 0; length <= 24; length++) {
      const bytes = content.subarray(0, length);
      expect(storedEntryFromBytes(bytes).crc32).toBe(Bun.hash.crc32(bytes));
    }
    expect(storedEntryFromBytes(content).crc32).toBe(Bun.hash.crc32(content));
  });
});

/**
 * The archive that fflate's own ZIP deflate writes for `parts`, in the order given, with the
 * writer's 64 KiB pushes.
 */
function fflate_archive(parts: Readonly<Record<string, Uint8Array>>): Uint8Array {
  const chunks: Uint8Array[] = [];
  const archive = new Zip((error, chunk) => {
    if (error) throw error;
    chunks.push(chunk);
  });
  for (const [name, data] of Object.entries(parts)) {
    const file = new ZipDeflate(name, { level: 6 });
    file.mtime = FIXED_ZIP_TIME;
    archive.add(file);
    for (let offset = 0; offset < data.length; offset += 64 * 1024) {
      file.push(data.subarray(offset, offset + 64 * 1024));
    }
    file.push(new Uint8Array(0), true);
  }
  archive.end();
  return new Uint8Array(Buffer.concat(chunks));
}

/**
 * Each entry's local header and central record, with the two fields that depend on the deflate
 * codec cleared: the compressed size and the local header offset.
 */
function entry_headers(bytes: Uint8Array): Uint8Array[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const eocd = bytes.length - 22;
  const headers: Uint8Array[] = [];
  let offset = view.getUint32(eocd + 16, true);
  for (let index = 0; index < view.getUint16(eocd + 10, true); index++) {
    const name_length = view.getUint16(offset + 28, true);
    const end =
      offset +
      46 +
      name_length +
      view.getUint16(offset + 30, true) +
      view.getUint16(offset + 32, true);
    const central = bytes.slice(offset, end);
    const local = view.getUint32(offset + 42, true);
    new DataView(central.buffer).setUint32(20, 0, true);
    new DataView(central.buffer).setUint32(42, 0, true);
    headers.push(bytes.slice(local, local + 30 + name_length), central);
    offset = end;
  }
  return headers;
}

describe("ZIP deflate", () => {
  const parts: Record<string, Uint8Array> = {
    "[Content_Types].xml": strToU8('<?xml version="1.0"?><Types/>'),
    "docProps/empty.xml": new Uint8Array(0),
    "xl/worksheets/sheet1.xml": strToU8(letters(300_000)),
  };
  // writeZip sorts the parts by name, so it gets them in another order.
  const unsorted = Object.entries(parts)
    .reverse()
    .map(([name, data]) => ({ name, data }));
  const native = () => createCodecContext("export", { compression: "native" });

  it("writes fflate's bytes by default, also where the runtime has CompressionStream", async () => {
    expect(typeof CompressionStream).toBe("function");
    expect(await writeZip(unsorted, createCodecContext("export"))).toEqual(fflate_archive(parts));
  });

  it("deflates with the runtime CompressionStream for native compression", async () => {
    const runtime = globalThis.CompressionStream;
    const formats: string[] = [];
    globalThis.CompressionStream = class extends runtime {
      constructor(format: CompressionFormat) {
        formats.push(format);
        super(format);
      }
    };
    try {
      await writeZip(unsorted, native());
    } finally {
      globalThis.CompressionStream = runtime;
    }
    expect(formats).toContain("deflate-raw");
  });

  it("writes the parts and ZIP headers of the fflate archive for native compression", async () => {
    const written = await writeZip(unsorted, native());
    const reference = fflate_archive(parts);
    expect(entry_headers(written)).toEqual(entry_headers(reference));
    expect(unzipSync(written)).toEqual(unzipSync(reference));
    const reader = await ZipReader.open(written, createCodecContext("import"));
    for (const [name, data] of Object.entries(parts)) expect(await reader.read(name)).toEqual(data);
  });

  it("writes fflate's bytes for native compression where the runtime has no CompressionStream", async () => {
    const runtime = globalThis.CompressionStream;
    Reflect.deleteProperty(globalThis, "CompressionStream");
    try {
      expect(await writeZip(unsorted, native())).toEqual(fflate_archive(parts));
    } finally {
      globalThis.CompressionStream = runtime;
    }
  });
});

/** Worksheets of 64 KiB or less, by the size that the archive declares, are parsed in one step. */
const ONE_STEP_PARSE_BYTES = 64 * 1024;
const SHEET_PART = "xl/worksheets/sheet1.xml";
const SMALL_SHEET_DATA =
  '<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>hello</t></is></c><c r="B1"><v>42</v></c></row></sheetData>';

/** Deterministic lowercase text that deflate cannot shrink much. */
function letters(length: number): string {
  let seed = 1;
  let text = "";
  for (let index = 0; index < length; index++) {
    seed = (Math.imul(seed, 1_103_515_245) + 12_345) >>> 0;
    text += String.fromCharCode(97 + ((seed >>> 16) % 26));
  }
  return text;
}

/** A package whose worksheet is exactly `size` bytes; a comment of varied text fills the remaining space. */
function sized_package(size: number, body = SMALL_SHEET_DATA): Uint8Array {
  const padding = size - worksheet(`${body}<!---->`).length;
  const xml = worksheet(`${body}<!--${letters(padding)}-->`);
  expect(xml.length).toBe(size);
  return rawXlsx({ sheets: [{ xml }] });
}

// The archive controls the declared size, so each limit must hold on both sides of the boundary.
describe.each([ONE_STEP_PARSE_BYTES, ONE_STEP_PARSE_BYTES + 1])(
  "at a declared worksheet size of %d bytes",
  (size) => {
    // The reader module reads every worksheet through one path; this checks the TypeScript reader's choice.
    it.skipIf(createCodecContext("import").sheetDataReader !== undefined)(
      "reads the cells on the path that the size selects",
      async () => {
        const buffered = spyOn(ZipReader.prototype, "read");
        try {
          // This file's codec, directly: the spy watches this module's ZipReader, and the
          // installed add-on may come from another copy of the package in the test run.
          const cells = JSON.stringify(
            sheetAt(await sheetwriteWorkbookBackend.fromXlsxWorkbook(sized_package(size))).cells,
          );
          expect(cells).toContain('"hello"');
          expect(cells).toContain("42");
          const sheet_reads = buffered.mock.calls.filter(([part]) => part === SHEET_PART);
          expect(sheet_reads.length).toBe(size > ONE_STEP_PARSE_BYTES ? 0 : 1);
        } finally {
          buffered.mockRestore();
        }
      },
    );

    it("enforces XML depth, text, element and entry size limits", async () => {
      const depth = createCodecContext("import").limits.maxXmlDepth + 1;
      const rows = Array.from(
        { length: 100 },
        (_, index) => `<row r="${index + 1}"><c r="A${index + 1}"><v>1</v></c></row>`,
      );
      const wide_row = Array.from(
        { length: 100 },
        (_, index) => `<c r="${colToA1(index)}1"><v>1</v></c>`,
      );
      const cases: [string, string, Record<string, number>][] = [
        ["maxXmlDepth", `${SMALL_SHEET_DATA}${"<a>".repeat(depth)}${"</a>".repeat(depth)}`, {}],
        [
          "maxXmlTextBytes",
          `<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>${letters(2_000)}</t></is></c></row></sheetData>`,
          { maxXmlTextBytes: 1_999 },
        ],
        // The other parts of this package have far fewer elements than the limit.
        [
          "maxXmlElements",
          `<sheetData><row r="1">${wide_row.join("")}</row></sheetData>`,
          { maxXmlElements: 100 },
        ],
        ["maxEntryUncompressedBytes", SMALL_SHEET_DATA, { maxEntryUncompressedBytes: size - 1 }],
      ];
      for (const [resource, body, resource_limits] of cases) {
        await expect(
          fromXlsxWorkbook(sized_package(size, body), { resourceLimits: resource_limits }),
          resource,
        ).rejects.toMatchObject({
          resource,
        });
      }
      // A row's elements are released once it is read, so only one row counts.
      const many_rows = await fromXlsxWorkbook(
        sized_package(size, `<sheetData>${rows.join("")}</sheetData>`),
        { resourceLimits: { maxXmlElements: 100 } },
      );
      expect(sheetAt(many_rows).rowCount).toBeGreaterThanOrEqual(100);
    });

    it("rejects worksheet data longer or shorter than the declared size", async () => {
      for (const actual of [size + 1, size - 1]) {
        const archive = patchEntries(sized_package(actual), ({ view, central, local, name }) => {
          if (name !== SHEET_PART) return;
          view.setUint32(central + CENTRAL_UNCOMPRESSED_SIZE, size, true);
          view.setUint32(local + LOCAL_UNCOMPRESSED_SIZE, size, true);
        });
        await expect(fromXlsxWorkbook(archive)).rejects.toThrow(
          actual > size
            ? `inflated size exceeds declaration for ${SHEET_PART}`
            : `inflated size mismatch for ${SHEET_PART}`,
        );
      }
    });
  },
);
