import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import type { DecodedStoredColumn, DecodedStoredTable, XlsxSourcePart } from "@sheetwrite/core";
import { unzipSync } from "fflate";

import { writeModelBackup } from "../src/model/container.js";
import { decodeStoredTables, readStoredTables } from "../src/model/stored-table-read.js";
import { answerStoredTableRequest } from "../src/model/stored-table-worker.js";

/*
 * excel-stored-table.zip holds the table store, dictionaries and column data
 * files of one model table that Excel 16.0.20625 made and saved: a Power
 * Query query loaded only to the Data Model, 1,500 rows of
 * `List.Numbers(1, 1500)` with, for row n: Id n; Region East/West/North/South
 * by n mod 4; Note "Item n"; Greek "Αθήνα n"; Amount round(n × 1.37, 2);
 * Ratio (n × 7919 mod 100003) / 997; Big n × 1000000007; Day 2024-01-01 plus
 * n mod 365 days; Flag n mod 3 = 0; Sparse n mod 50 when n mod 10 = 0, else
 * blank; Run n div 100. Excel chose value encodings (Id, Amount, Day), hash
 * dictionaries of longs and reals, a plain text page (Region), Huffman pages
 * of one character set (Note) and of several (Greek), and RLE runs.
 */
const STORE = unzipSync(
  new Uint8Array(readFileSync(new URL("fixtures/excel-stored-table.zip", import.meta.url))),
);
const TABLE = Object.keys(STORE)
  .find((name) => name.endsWith(".0.tbl.xml"))
  ?.slice(0, -".0.tbl.xml".length);
const MAX_BYTES = 1 << 24;
const REGIONS = ["East", "West", "North", "South"];
const DAY_ZERO = Date.UTC(1899, 11, 30);
const DAY_MS = 86_400_000;

/** A model part holding `files`, as Excel's backup stores them. */
function model_part(files: Readonly<Record<string, Uint8Array>>): Uint8Array {
  return writeModelBackup({
    databaseId: "4D1B1E83-0D43-4F41-8C3B-0E3F1A2B3C4D",
    partitions: [],
    groups: [
      {
        objectClass: 7,
        id: "Sales",
        name: "Sales",
        objectVersion: 0,
        folder: "db.0.db\\Sales.0.dim",
        objectId: "9C0D1E2F-3A4B-4C5D-8E6F-7A8B9C0D1E2F",
        files: Object.entries(files).map(([name, content]) => ({
          path: `db.0.db\\Sales.0.dim\\${name}`,
          content,
        })),
      },
    ],
  });
}

/** The value of row `row` of `column`, as its encoding gives it; `null` for a blank. */
function value(column: DecodedStoredColumn, row: number): string | number | null {
  const id = column.ids[row] ?? 2;
  if (id < 3) return null;
  const values = column.values;
  if (values.encoding === "arithmetic") return (id + values.base) / values.magnitude;
  if (values.encoding === "numbers") return values.numbers[id - 3] ?? null;
  return values.text.slice(values.ends[id - 4] ?? 0, values.ends[id - 3]);
}

/** The table after `change` of the rows of its column Note. */
function read_with_note(change: (note: Uint8Array) => Uint8Array): DecodedStoredTable {
  const name = Object.keys(STORE).find((file) => file.endsWith(".Note.0.idf"));
  const note = STORE[name ?? ""];
  if (TABLE === undefined || name === undefined || note === undefined) {
    throw new Error("the fixture has no rows of Note");
  }
  const part = model_part({ ...STORE, [name]: change(note) });
  const [table] = decodeStoredTables(
    part,
    readStoredTables(part, [{ id: TABLE, name: "Sales" }], MAX_BYTES),
    MAX_BYTES,
  );
  if (table === undefined) throw new Error("no table");
  return table;
}

function decoded(): DecodedStoredTable {
  if (TABLE === undefined) throw new Error("the fixture has no table store");
  const part = model_part(STORE);
  const [table] = readStoredTables(part, [{ id: TABLE, name: "Sales" }], MAX_BYTES);
  if (table === undefined) throw new Error("no table read");
  const [rows] = decodeStoredTables(part, [table], MAX_BYTES);
  if (rows === undefined) throw new Error("no rows decoded");
  return rows;
}

describe("stored tables", () => {
  it("reads the columns, types and rows of Excel's table store", () => {
    if (TABLE === undefined) throw new Error("the fixture has no table store");
    const [table] = readStoredTables(model_part(STORE), [{ id: TABLE, name: "Sales" }], MAX_BYTES);
    expect(table).toEqual({
      id: `excel-model:${TABLE}`,
      name: "Sales",
      rows: 1500,
      columns: [
        { id: "Id", name: "Id", type: "whole" },
        { id: "Region", name: "Region", type: "text" },
        { id: "Note", name: "Note", type: "text" },
        { id: "Greek", name: "Greek", type: "text" },
        { id: "Amount", name: "Amount", type: "decimal" },
        { id: "Ratio", name: "Ratio", type: "decimal" },
        { id: "Big", name: "Big", type: "whole" },
        { id: "Day", name: "Day", type: "date" },
        { id: "Flag", name: "Flag", type: "boolean" },
        { id: "Sparse", name: "Sparse", type: "whole" },
        { id: "Run", name: "Run", type: "whole" },
      ],
      source: { table: TABLE },
    });
  });

  it("reads a table store whose version Excel counted up after a change of the table", () => {
    if (TABLE === undefined) throw new Error("the fixture has no table store");
    const name = `${TABLE}.0.tbl.xml`;
    const { [name]: store, ...rest } = STORE;
    if (store === undefined) throw new Error("no table store");
    const part = model_part({ ...rest, [`${TABLE}.1.tbl.xml`]: store });
    const [table] = readStoredTables(part, [{ id: TABLE, name: "Sales" }], MAX_BYTES);
    expect(table?.rows).toBe(1500);
    expect(table?.columns.map((column) => column.id)).toEqual([
      "Id",
      "Region",
      "Note",
      "Greek",
      "Amount",
      "Ratio",
      "Big",
      "Day",
      "Flag",
      "Sparse",
      "Run",
    ]);
  });

  it("decodes every row of every column as Excel stored it", () => {
    const table = decoded();
    const column = (id: string) => {
      const found = table.columns.find((candidate) => candidate.id === id);
      if (found === undefined) throw new Error(`no column ${id}`);
      return found;
    };
    const ids = new Set<number>();
    const wrong: string[] = [];
    for (let row = 0; row < table.rows; row += 1) {
      const n = Number(value(column("Id"), row));
      ids.add(n);
      const day = new Date(Date.UTC(2024, 0, 1) + (n % 365) * DAY_MS).getTime();
      const expected: Record<string, string | number | null> = {
        Region: REGIONS[n % 4] ?? "",
        Note: `Item ${n}`,
        Greek: `Αθήνα ${n}`,
        Amount: Math.round(n * 137) / 100,
        Ratio: ((n * 7919) % 100003) / 997,
        Big: n * 1000000007,
        Day: (day - DAY_ZERO) / DAY_MS,
        Flag: n % 3 === 0 ? 1 : 0,
        Sparse: n % 10 === 0 ? n % 50 : null,
        Run: Math.floor(n / 100),
      };
      for (const [id, want] of Object.entries(expected)) {
        const got = value(column(id), row);
        const close =
          typeof want === "number" && typeof got === "number" && Math.abs(got - want) < 1e-9;
        if (!close && got !== want)
          wrong.push(`row ${row} (Id ${n}) ${id}: ${String(got)} ≠ ${String(want)}`);
      }
    }
    expect(wrong.slice(0, 5)).toEqual([]);
    expect(ids.size).toBe(1500);
  });

  it("refuses a column data file that ends before its rows, already when the workbook is opened", () => {
    expect(() => read_with_note((note) => note.subarray(0, 64))).toThrow("a file ends early");
  });

  it("reads rows that Excel packed in several pieces", () => {
    // Excel numbers each piece by the packed rows before it: the second one here follows 1,000.
    const in_pieces = (second: number) => (note: Uint8Array) => {
      const changed = note.slice();
      const runs = new Int32Array(changed.buffer, 8, 4);
      expect([...runs]).toEqual([-1, 1500, 0, 0]);
      runs.set([-1, 1000, second, 500]);
      return changed;
    };

    expect(read_with_note(in_pieces(-1001))).toEqual(decoded());
    // A piece that doesn't fit is an error, so its rows are never taken for blanks.
    expect(() => read_with_note(in_pieces(-7))).toThrow("out of place");
  });

  it("answers a worker request with the rows and transfers every buffer behind them", () => {
    if (TABLE === undefined) throw new Error("the fixture has no table store");
    const bytes = model_part(STORE);
    const tables = readStoredTables(bytes, [{ id: TABLE, name: "Sales" }], MAX_BYTES);
    const part: XlsxSourcePart = {
      name: "xl/model/item.data",
      contentType: "application/vnd.openxmlformats-officedocument.model+data",
      method: 0,
      crc32: 0,
      uncompressedSize: bytes.length,
      data: btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join("")),
    };
    const { reply, transfer } = answerStoredTableRequest({ part, tables, maxBytes: MAX_BYTES });
    if (!("decoded" in reply)) throw new Error(reply.error);
    expect(reply.decoded).toEqual([decoded()]);
    const behind = reply.decoded
      .flatMap((rows) => rows.columns)
      .flatMap((column): ArrayBufferLike[] => [
        column.ids.buffer,
        ...(column.values.encoding === "text" ? [column.values.ends.buffer] : []),
        ...(column.values.encoding === "numbers" ? [column.values.numbers.buffer] : []),
      ]);
    const transferred: ArrayBufferLike[] = transfer;
    for (const buffer of behind) expect(transferred).toContain(buffer);

    // A part that cannot be read answers why, and transfers nothing.
    const broken = answerStoredTableRequest({
      part: { ...part, data: btoa("not a model") },
      tables,
      maxBytes: MAX_BYTES,
    });
    expect("error" in broken.reply).toBe(true);
    expect(broken.transfer).toEqual([]);
  });
});
