import { beforeAll, describe, expect, it } from "bun:test";

import {
  type ChartDefinition,
  initSheetwrite,
  type SheetSnapshot,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { createCodecContext } from "../src/resources.js";
import { readableMetadata } from "../src/sidecar-repair.js";
import { book, collectWarnings, range, sheet, sheetAt } from "./workbook-fixtures.js";

const LOCKS = 17;
const NOTES = 17;

/** The check sorts locks by their IDs as text. */
const lock_id = (at: number) => `lock${String(at).padStart(2, "0")}`;

/** A sheet with one lock, note and column per number, whose names say which one it is. */
function numbered_sheet(extra: Partial<SheetSnapshot> = {}): SheetSnapshot {
  return sheet("s", "Orders", [], {
    rowCount: 40,
    columns: Array.from({ length: 6 }, (_, at) => ({ key: `c${at}`, header: `C${at}`, width: 80 })),
    protectedRanges: Array.from({ length: LOCKS }, (_, at) => ({
      id: lock_id(at),
      label: `Lock ${at}`,
      ranges: [range("s", at, 0)],
    })),
    notes: Array.from({ length: NOTES }, (_, at) => ({
      addr: { sheet: "s", row: at, col: 1 },
      text: `note ${at}`,
    })),
    ...extra,
  });
}

/** The fields of a saved sheet that a test breaks. */
interface SavedSheet {
  columns: { key: unknown; width: unknown }[];
  protectedRanges: { ranges: unknown; permissionKey?: unknown }[];
  notes: { text: unknown }[];
  charts: { anchor: { row: number } }[];
}

/** A workbook with the sheet `orders` as its file has it, after `damage`. */
function damaged(orders: SheetSnapshot, damage: (saved: SavedSheet) => void): unknown {
  const saved: { sheets: [SavedSheet] } = JSON.parse(JSON.stringify(book([orders])));
  damage(saved.sheets[0]);
  return saved;
}

/** What the repair gives for `orders` after `damage`, with its warnings. */
function repaired(orders: SheetSnapshot, damage: (saved: SavedSheet) => void) {
  const saved = damaged(orders, damage);
  const { warnings, onWarning: on_warning } = collectWarnings();
  const read = readableMetadata(saved, createCodecContext("import", { onWarning: on_warning }));
  if (!("snapshot" in read)) throw new Error(`refused${read.fault}`);
  return { sheet: sheetAt(read.snapshot), warnings };
}

const messages = (warnings: readonly XlsxWorkbookWarning[]) =>
  warnings.map(({ message }) => message);

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("Sheetwrite's own data with entries that can't be read", () => {
  it("loses exactly those, whatever their order and mixture", () => {
    let seed = 7;
    const chance = (): number => {
      seed = (seed * 48_271) % 2_147_483_647;
      return seed / 2_147_483_647;
    };
    for (let round = 0; round < 60; round++) {
      const bad_locks = new Set<number>();
      const bad_notes = new Set<number>();
      const bad_widths = new Set<number>();
      const { sheet: read } = repaired(numbered_sheet(), (saved) => {
        for (let at = 0; at < LOCKS; at++) {
          if (chance() < 0.4) bad_locks.add(at);
          if (chance() < 0.4) bad_notes.add(at);
        }
        for (let at = 0; at < 6; at++) if (chance() < 0.3) bad_widths.add(at);
        for (const at of bad_locks) saved.protectedRanges[at]!.ranges = "everything";
        for (const at of bad_notes) saved.notes[at]!.text = at;
        for (const at of bad_widths) saved.columns[at]!.width = "wide";
      });

      const kept = (count: number, bad: ReadonlySet<number>) =>
        Array.from({ length: count }, (_, at) => at).filter((at) => !bad.has(at));
      expect((read.protectedRanges ?? []).map(({ id }) => id)).toEqual(
        kept(LOCKS, bad_locks).map(lock_id),
      );
      expect((read.notes ?? []).map(({ text }) => text)).toEqual(
        kept(NOTES, bad_notes).map((at) => `note ${at}`),
      );
      expect(read.columns.map(({ key }) => key)).toEqual(["c0", "c1", "c2", "c3", "c4", "c5"]);
      expect(read.columns.map(({ width }) => width)).toEqual(
        read.columns.map((_, at) => (bad_widths.has(at) ? 75 : 80)),
      );
    }
  });

  it("gives a column a key of its own when it has none, or another one's", () => {
    const { sheet: read } = repaired(numbered_sheet(), (saved) => {
      saved.columns[1]!.key = "c0";
      saved.columns[2]!.key = 5;
      saved.columns[4]!.key = "column3";
    });

    const keys = read.columns.map(({ key }) => key);
    expect(new Set(keys).size).toBe(6);
    expect([keys[0], keys[3], keys[4], keys[5]]).toEqual(["c0", "c3", "column3", "c5"]);
    expect(read.protectedRanges).toHaveLength(LOCKS);
  });

  it("keeps the good charts beside a bad one", () => {
    const chart = (id: string, row: number): ChartDefinition => ({
      id,
      kind: "column",
      anchor: { row, col: 0, offsetX: 0, offsetY: 0, width: 200, height: 100 },
      series: [{ values: range("s", 0, 0, 3, 0) }],
    });
    const charts = [chart("first", 0), chart("lost", 1), chart("last", 2)];
    const { sheet: read, warnings } = repaired(numbered_sheet({ charts }), (saved) => {
      // Past the last row, for which the check names only the whole list.
      saved.charts[1]!.anchor.row = 9_999;
    });

    expect(read.charts?.map(({ id }) => id)).toEqual(["first", "last"]);
    expect(messages(warnings)).toEqual([expect.stringContaining('chart "lost"')]);
  });

  it("names every lost lock, also when other warnings have used up the limit", () => {
    const saved = damaged(numbered_sheet(), ({ protectedRanges: locks, notes }) => {
      Object.assign(locks[3] ?? {}, {
        ranges: [range("s", 3, 0), range("s", 8, 2, 9, 3)],
        permissionKey: 1,
      });
      for (const note of notes) note.text = 1;
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const context = createCodecContext("import", { onWarning: on_warning });
    context.warningCount = 64;

    expect(readableMetadata(saved, context)).toHaveProperty("snapshot");
    expect(messages(warnings)).toEqual([
      expect.stringContaining('Orders: protected range "Lock 3" (A4:A4, C9:D10)'),
    ]);
    expect(warnings[0]?.lost).toContain('"Lock 3" (A4:A4, C9:D10)');
  });

  it("counts the entries that it doesn't name", () => {
    const notes = Array.from({ length: 30 }, (_, row) => ({
      addr: { sheet: "s", row, col: 1 },
      text: `note ${row}`,
    }));
    const { sheet: read, warnings } = repaired(numbered_sheet({ notes }), (saved) => {
      for (const note of saved.notes) note.text = 1;
    });

    expect(read.notes ?? []).toEqual([]);
    expect(warnings).toHaveLength(21);
    expect(warnings.at(-1)?.message).toContain("10 more entries");
  });
});
