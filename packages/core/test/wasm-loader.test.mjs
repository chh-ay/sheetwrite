import { afterAll, describe, expect, it } from "bun:test";
import { readFile } from "node:fs/promises";

import { createLoader } from "../../wasm/loader-state.mjs";

describe("WASM loader lifecycle", () => {
  it("deduplicates one source, rejects a conflicting source, and retries after failure", async () => {
    const gate = Promise.withResolvers();
    const calls = [];
    const loader = createLoader(async (source) => {
      calls.push(source);
      await gate.promise;
    });

    const first = loader.load("deferred");
    const duplicate = loader.load("deferred");
    await expect(loader.load("other")).rejects.toThrow("different source while initialization");
    expect(loader.isLoaded()).toBe(false);
    gate.resolve();
    await Promise.all([first, duplicate]);
    expect(loader.isLoaded()).toBe(true);
    expect(calls).toEqual(["deferred"]);

    await loader.load("other");
    expect(calls).toEqual(["deferred"]);

    let fail = true;
    const retrying = createLoader(async () => {
      if (fail) {
        fail = false;
        throw new Error("transient compile failure");
      }
    });

    await expect(retrying.load("retry")).rejects.toThrow("transient compile failure");
    expect(retrying.isLoaded()).toBe(false);
    await retrying.load("retry");
    expect(retrying.isLoaded()).toBe(true);
  });

  it("lets an in-flight load() own the published source before an engine adopts it", async () => {
    const gate = Promise.withResolvers();
    const calls = [];
    const published = [];
    const loader = createLoader(async (source) => {
      calls.push(source);
      await gate.promise;
    });

    const loading = loader.load("loaded");
    const adopting = loader.adopt("engine", () => published.push("engine"));
    gate.resolve();
    await Promise.all([loading, adopting]);
    expect(loader.isLoaded()).toBe(true);
    expect(published).toEqual([]);
    expect(calls).toEqual(["loaded"]);

    const failing = createLoader(async () => {
      throw new Error("compile failure");
    });
    const failed = failing.load("broken");
    const adopted = failing.adopt("engine", () => published.push("engine"));
    await expect(failed).rejects.toThrow("compile failure");
    await adopted;
    expect(failing.isLoaded()).toBe(true);
    expect(published).toEqual(["engine"]);

    await failing.load("other");
  });

  it("keeps published exports on the first adopted module", async () => {
    const probe = Bun.spawn(
      [process.execPath, new URL("./published-module-probe.mjs", import.meta.url).pathname],
      { stdout: "pipe", stderr: "pipe" },
    );
    const [stdout, stderr, exit_code] = await Promise.all([
      new Response(probe.stdout).text(),
      new Response(probe.stderr).text(),
      probe.exited,
    ]);
    expect(exit_code, `${stdout}\n${stderr}`).toBe(0);
    expect(stdout).toContain("published exports keep the first adopted module");
  });

  // The generated module initializes once per process, so in a full run only the first case
  // reaches init(): the explicit module, which nothing else loads. Coverage runs the packaged
  // default case alone by its name ("packaged default binary").
  for (const source of ["an explicit compiled module", "its packaged default binary"]) {
    it(`initializes the Node loader from ${source}`, async () => {
      const module =
        source === "an explicit compiled module"
          ? await WebAssembly.compile(
              await readFile(new URL("../../wasm/pkg/sheetwrite_wasm_bg.wasm", import.meta.url)),
            )
          : undefined;
      const loader = await import(
        `../../wasm/loader-node.mjs?${encodeURIComponent(source)}=${Date.now()}`
      );

      expect(loader.isLoaded()).toBe(false);
      await loader.load(module);
      expect(loader.isLoaded()).toBe(true);
    });
  }
});

const KIND_NUMBER = 1;
const KIND_TEXT = 2;
/** CJK text takes three UTF-8 bytes per UTF-16 unit and an emoji four per two, so the offsets differ. */
const TEXTS = ["東京", "😀 emoji", "", "ascii"];

/** The UTF-8 buffer and offsets of `texts`, built by hand as the raw block methods take them. */
function packed_by_hand(texts) {
  const encoder = new TextEncoder();
  const parts = texts.map((text) => encoder.encode(text));
  const offsets = new Uint32Array(parts.length + 1);
  parts.forEach((part, index) => (offsets[index + 1] = offsets[index] + part.length));
  const bytes = new Uint8Array(offsets[parts.length]);
  parts.forEach((part, index) => bytes.set(part, offsets[index]));
  return { bytes, offsets };
}

/** The formulas joined, with the cumulative UTF-16 ends the raw formula batch calls take. */
function joined_by_hand(formulas) {
  let end = 0;
  return {
    joined: formulas.join(""),
    ends: Uint32Array.from(formulas, (formula) => (end += formula.length)),
  };
}

/** Kind, number and text of every cell of a `rows` × `cols` sheet, row by row. */
function sheet_cells(store, sheet, rows, cols) {
  const cells = [];
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) {
      const cell = store.getCell(sheet, row, col);
      try {
        cells.push({ kind: cell.kind, num: cell.num, text: cell.string });
      } finally {
        cell.free();
      }
    }
  }
  return cells;
}

// Each block function against its raw store method on a fresh 2 × 2 sheet. The formula entry
// sits between text entries, so the text offsets must skip it.
const BLOCK_WRITES = [
  {
    helper: "setSparseCells",
    cells: {
      offsets: Uint32Array.of(0, 1, 2, 3),
      kinds: Uint8Array.of(KIND_TEXT, KIND_NUMBER, 0, KIND_TEXT),
      numbers: Float64Array.of(0, 42, 0, 0),
      texts: [TEXTS[0], undefined, undefined, TEXTS[1]],
      styles: new Uint32Array(4),
      formulaOffsets: Uint32Array.of(2),
      formulaSources: ["=B1*2"],
    },
    raw: (store, sheet, text, cells) =>
      store.setSparseBlock(
        sheet,
        0,
        0,
        2,
        2,
        cells.offsets,
        cells.kinds,
        cells.numbers,
        text.bytes,
        text.offsets,
        cells.styles,
        cells.formulaOffsets,
        cells.formulaSources,
      ),
  },
  {
    helper: "setBlockCells",
    cells: {
      kinds: Uint8Array.of(KIND_TEXT, KIND_NUMBER, 0, KIND_TEXT),
      numbers: Float64Array.of(0, 42, 0, 0),
      texts: [TEXTS[0], undefined, undefined, TEXTS[1]],
      styles: new Uint32Array(4),
      formulaOffsets: Uint32Array.of(2),
      formulaSources: ["=B1*2"],
    },
    raw: (store, sheet, text, cells) =>
      store.setBlockPacked(
        sheet,
        0,
        0,
        2,
        2,
        cells.kinds,
        cells.numbers,
        text.bytes,
        text.offsets,
        cells.styles,
        cells.formulaOffsets,
        cells.formulaSources,
      ),
  },
  {
    // Column by column: A1, A2, B1, B2.
    helper: "setColumnBlockCells",
    cells: {
      kinds: Uint8Array.of(KIND_TEXT, 0, KIND_NUMBER, KIND_TEXT),
      numbers: Float64Array.of(0, 0, 42, 0),
      texts: [TEXTS[0], undefined, undefined, TEXTS[1]],
      styles: new Uint32Array(4),
      formulaOffsets: Uint32Array.of(1),
      formulaSources: ["=B1*2"],
    },
    raw: (store, sheet, text, cells) =>
      store.setColumnBlockPacked(
        sheet,
        0,
        0,
        2,
        2,
        cells.kinds,
        cells.numbers,
        text.bytes,
        text.offsets,
        cells.styles,
        cells.formulaOffsets,
        cells.formulaSources,
      ),
  },
];

describe("plain-value engine functions", () => {
  // Loaded by the first test, after the lifecycle tests above own the published module.
  let loading;
  const loaded = () =>
    (loading ??= import("../../wasm/loader-node.mjs").then(async (loader) => ({
      loader,
      engine: await loader.createEngine(),
    })));
  afterAll(async () => {
    if (loading !== undefined) (await loading).engine.retire();
  });

  it("packs texts as the raw block methods take them", async () => {
    const { loader } = await loaded();
    for (const texts of [TEXTS, ["only", "ascii"], []]) {
      const { textBuf: text_buf, textOffsets: text_offsets } = loader.packTexts(texts);
      const expected = packed_by_hand(texts);
      expect([...text_buf]).toEqual([...expected.bytes]);
      expect([...text_offsets]).toEqual([...expected.offsets]);
    }
  });

  it("packs the bytes that Rust writes for the same block", async () => {
    const { loader } = await loaded();
    const file = new URL(
      "../../../crates/document/src/cell_block/bytes/version-1.hex",
      import.meta.url,
    );
    const lines = (await readFile(file, "utf8")).split("\n");
    const example = lines.flatMap((line) => line.split("#")[0].match(/[0-9a-f]{2}/g) ?? []);

    const packed = loader.packCellBlock({
      rows: 3,
      cols: 2,
      kinds: Uint8Array.of(1, 2, 0, 3, 0, 0),
      numbers: Float64Array.of(1.5, 0, 0, 1, 0, 0),
      texts: ["", "Zoë", "", "", "", ""],
      styles: new Uint32Array(6).fill(7),
      formulaOffsets: Uint32Array.of(4),
      formulaSources: ["=A1"],
    });

    expect([...packed]).toEqual(example.map((byte) => Number.parseInt(byte, 16)));
  });

  it("packs no block whose lists don't fit together", async () => {
    const { loader } = await loaded();
    const two_blanks = { rows: 2, cols: 1, kinds: Uint8Array.of(0, 0) };
    const misfits = {
      "a formula outside": { formulaOffsets: Uint32Array.of(2), formulaSources: ["=1"] },
      "two formulas in a cell": {
        formulaOffsets: Uint32Array.of(1, 1),
        formulaSources: ["=1", "=2"],
      },
      "a formula without a place": { formulaSources: ["=1"] },
      "a formula's kind": { kinds: Uint8Array.of(8, 0) },
      "too few numbers": { kinds: Uint8Array.of(1, 1), numbers: Float64Array.of(1) },
      "too few texts": { kinds: Uint8Array.of(2, 2), texts: ["a"] },
      "a number without numbers": { kinds: Uint8Array.of(1, 0) },
      "a boolean without numbers": { kinds: Uint8Array.of(3, 0) },
      "a text without texts": { kinds: Uint8Array.of(2, 0) },
      "a text that isn't there": { kinds: Uint8Array.of(0, 2), texts: ["", undefined] },
      "too few styles": { styles: Uint32Array.of(1) },
      "half a boolean": { kinds: Uint8Array.of(3, 0), numbers: Float64Array.of(0.5, 0) },
    };
    for (const [name, misfit] of Object.entries(misfits)) {
      expect(() => loader.packCellBlock({ ...two_blanks, ...misfit }), name).toThrow(RangeError);
    }
  });

  it("gives each opening of the same bytes versions of its own", async () => {
    const { engine } = await loaded();
    const saved = new engine.CellStore();
    const bytes = saved.exportMemoryState();
    const opened = [saved, ...[1, 2].map(() => engine.CellStore.importMemoryState(bytes))];
    try {
      const versions = opened.map((store) => JSON.parse(store.check("[]", "{}", [])).version);
      expect(new Set(versions).size).toBe(3);
      for (const version of versions) expect(version).toMatch(/^[0-9a-f]{16}-0$/);
    } finally {
      for (const store of opened) store.free();
    }
  });

  it("refuses an edit that was planned for another version or another opening", async () => {
    const { engine } = await loaded();
    const type = (store, text, expectedVersion) => {
      const edits = [{ action: "enterText", target: "Data!A1", text }];
      return JSON.parse(store.edit(JSON.stringify(edits), JSON.stringify({ expectedVersion }), []));
    };
    const seen = (store) => sheet_cells(store, 0, 1, 1)[0].num;

    const before = new engine.CellStore();
    before.setSheetName(before.addSheet(4, 8), "s", "Data");
    const after = engine.CellStore.importMemoryState(before.exportMemoryState());
    try {
      // Two grids have seen the same version, and the first one edits.
      const both_saw = type(before, "1").version;
      const newest = type(before, "2", both_saw).version;
      const late = type(before, "3", both_saw);
      expect([late.status, late.problems[0].code]).toEqual(["refused", "workbook-changed"]);
      expect([late.version, seen(before)]).toEqual([newest, 2]);

      // As many edits after a restart, so only the opening is another one.
      const restarted = [type(after, "1"), type(after, "2")][1].version;
      const from_before = type(after, "3", newest);
      expect(from_before.status).toBe("refused");
      expect([from_before.version, seen(after)]).toEqual([restarted, 2]);
      expect(type(after, "3", restarted).status).toBe("changed");
    } finally {
      before.free();
      after.free();
    }
  });

  it("opens a workbook from pieces, and nobody takes a waiting formula for a value", async () => {
    const { loader, engine } = await loaded();
    const head = {
      version: 1,
      sheets: [
        {
          sheetId: "s",
          name: "Data",
          cells: ["A1", "B1"],
          objects: [{ type: "merge", object: { id: "m", area: "D1:E2" } }],
        },
      ],
    };
    const value = loader.packCellBlock({
      rows: 1,
      cols: 1,
      kinds: Uint8Array.of(KIND_NUMBER),
      numbers: Float64Array.of(4),
    });
    const formula = loader.packCellBlock({
      rows: 1,
      cols: 1,
      kinds: Uint8Array.of(0),
      formulaOffsets: Uint32Array.of(0),
      formulaSources: ["=A1*2"],
    });

    const open = () => {
      const opening = new engine.OpeningWorkbook(JSON.stringify(head));
      opening.addCells("s", "B1", formula);
      opening.addCells("s", "A1", value);
      expect(opening.take()).toBeUndefined();
      let answer = JSON.parse(opening.advance());
      while (answer.status === "unfinished") answer = JSON.parse(opening.advance());
      const store = opening.take();
      opening.free();
      return { answer, store };
    };

    const { answer, store } = open();
    const clicked = open().store;
    const pressed = open().store;
    try {
      expect(answer).toMatchObject({ status: "opened", savedResultsHold: false, problems: [] });
      expect(answer.sheets).toEqual([
        { sheetId: "s", name: "Data", sheet: 0, usedRows: 1, usedColumns: 2 },
      ]);
      expect(JSON.parse(store.sheetObjects(0, "merge"))).toHaveLength(1);
      const size = [store.rowCount(0), store.colCount(0)];
      expect(store.version()).toBe(answer.version);
      expect(JSON.parse(store.tabs())).toMatchObject([{ sheetId: "s", name: "Data" }]);
      expect(JSON.parse(store.sheetSettings("s"))).toEqual({});
      expect(store.rowSizes("s")).toHaveLength(0);
      expect(() => store.exportMemoryState()).toThrow(/formulas/);
      expect(() => store.exportMemoryPiece(0)).toThrow(/formulas/);

      expect(JSON.parse(store.readFormulas(1_000))).toEqual({ isFinished: true, problems: [] });
      expect(store.formulaSource(0, 0, 1)).toBe("=A1*2");
      expect(sheet_cells(store, 0, 1, 2).map((cell) => cell.num)).toEqual([4, 8]);
      expect([store.rowCount(0), store.colCount(0)]).toEqual(size);
      const copy = engine.CellStore.importMemoryState(store.exportMemoryState());
      expect(copy.formulaSource(0, 0, 1)).toBe("=A1*2");
      copy.free();

      // Somebody presses a key or clicks before the page has read the formulas.
      expect(pressed.dataEdge(0, 0, 0, 0, 1)).toBe(1);
      expect([...clicked.currentRegion(0, 0, 0)]).toEqual([0, 0, 0, 1]);
      const cell = clicked.getCell(0, 0, 1);
      expect(cell.num).toBe(8);
      cell.free();
    } finally {
      pressed.free();
      clicked.free();
      store.free();
    }
  });

  it("answers with the reason when a workbook can't be opened", async () => {
    const { engine } = await loaded();
    const csv = new TextEncoder().encode("sku,quantity\n1,2");
    expect(JSON.parse(engine.fileKind(csv))).toEqual({ kind: "unknown" });

    const opening = engine.OpeningWorkbook.ofFile(csv);
    try {
      const refused = JSON.parse(opening.advance());
      expect([refused.status, refused.problems[0].code]).toEqual(["refused", "not-a-workbook"]);
      expect(opening.take()).toBeUndefined();
    } finally {
      opening.free();
    }
  });

  for (const write of BLOCK_WRITES) {
    it(`${write.helper} writes the cells its raw method writes`, async () => {
      const { loader, engine } = await loaded();
      const through_helper = new engine.CellStore();
      const through_raw = new engine.CellStore();
      try {
        const helper_sheet = through_helper.addSheet(2, 2);
        const raw_sheet = through_raw.addSheet(2, 2);
        const block = { row: 0, col: 0, rows: 2, cols: 2, ...write.cells };
        const strings = TEXTS.slice(0, 2);

        expect(loader[write.helper](through_helper, helper_sheet, block)).toBe(0);
        expect(write.raw(through_raw, raw_sheet, packed_by_hand(strings), write.cells)).toBe(0);
        through_helper.recompute(helper_sheet);
        through_raw.recompute(raw_sheet);

        const cells = sheet_cells(through_helper, helper_sheet, 2, 2);
        expect(cells).toEqual(sheet_cells(through_raw, raw_sheet, 2, 2));
        expect(cells.map((cell) => cell.text ?? cell.num)).toEqual([
          strings[0],
          42,
          84,
          strings[1],
        ]);
      } finally {
        through_helper.free();
        through_raw.free();
      }
    });
  }

  it("converts formulas to and from XLSX as convertXlsxFormulas does, keeping unchanged ones", async () => {
    const { loader, engine } = await loaded();
    const formulas = ['=CONCAT("東京😀", A1)', "=SUM(A1:A3)", '=TEXTJOIN("😀", TRUE, A1:A3)'];
    const raw = (sources, exporting, legacy = false) => {
      const { joined, ends } = joined_by_hand(sources);
      const indices = new Uint32Array(sources.length);
      const converted = sources.slice();
      engine
        .convertXlsxFormulas(joined, ends, exporting, legacy, [], "", indices)
        .forEach((formula, position) => (converted[indices[position]] = formula));
      return converted;
    };

    const saved = loader.formulasToXlsx(engine, formulas);
    expect(saved).toEqual(raw(formulas, true));
    expect(saved).toEqual([
      '=_xlfn.CONCAT("東京😀", A1)',
      "=SUM(A1:A3)",
      '=_xlfn.TEXTJOIN("😀", TRUE, A1:A3)',
    ]);
    expect(saved[1]).toBe(formulas[1]);
    expect(loader.formulasFromXlsx(engine, saved)).toEqual(raw(saved, false));
    expect(loader.formulasFromXlsx(engine, saved)).toEqual(formulas);
    const legacy = ['=A1:A3&"😀"', "=SUM(A1:A3)"];
    expect(loader.formulasFromXlsx(engine, legacy, true)).toEqual(raw(legacy, false, true));
    expect(loader.formulasFromXlsx(engine, legacy, true)).toEqual(['=@A1:A3&"😀"', "=SUM(A1:A3)"]);
    expect(loader.formulasToXlsx(engine, [])).toEqual([]);
  });

  it("finds array formulas as xlsxArrayFormulas does", async () => {
    const { loader, engine } = await loaded();
    const formulas = ['="😀東京"', "=SEQUENCE(3)", "=SUM(A1)", '=A1:A3&"😀"'];
    const { joined, ends } = joined_by_hand(formulas);

    const indices = loader.arrayFormulaIndices(engine, formulas);
    expect([...indices]).toEqual([...engine.xlsxArrayFormulas(joined, ends)]);
    expect([...indices]).toEqual([1, 3]);
    expect([...loader.arrayFormulaIndices(engine, [])]).toEqual([]);
  });

  it("writes formulas for an XLSX export as the two calls do, in one", async () => {
    const { loader, engine } = await loaded();
    const formulas = ['=CONCAT("東京😀", A1)', "=SEQUENCE(3)", "=SUM(A1)", '=@A1:A3&"😀"'];

    const exported = loader.formulasForXlsxExport(engine, formulas);
    expect(exported.formulas).toEqual(loader.formulasToXlsx(engine, formulas));
    expect([...exported.arrayIndices]).toEqual([...loader.arrayFormulaIndices(engine, formulas)]);
    expect(exported.formulas[2]).toBe(formulas[2]);
    expect([...exported.arrayIndices]).toEqual([1]);
    expect(loader.formulasForXlsxExport(engine, [])).toEqual({
      formulas: [],
      arrayIndices: new Uint32Array(),
    });
  });
});
