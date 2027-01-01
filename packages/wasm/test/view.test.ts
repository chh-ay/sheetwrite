import { expect, it } from "bun:test";

import { createEngine } from "../loader-node.mjs";

/** Reads the panes as `view` in `crates/wasm/src/view.rs` describes them. */
function decoded(packed: Uint8Array) {
  const panes = [];
  for (let start = 0; start < packed.length;) {
    const bytes = packed.slice(
      start,
      start + new DataView(packed.buffer, start).getUint32(0, true),
    );
    start += bytes.length;
    let at = 32;
    const numbers = (count: number) => {
      const found = new Uint32Array(bytes.buffer, at, count);
      at += 4 * count;
      return [...found];
    };
    const [, cells = 0, merges = 0, looks = 0, locales = 0, unknown = 0, shown = 0, utf8 = 0] =
      new Uint32Array(bytes.buffer, 0, 8);
    const values = [...new Float64Array(bytes.buffer, at, cells)];
    at += 8 * cells;
    const ends = numbers(cells);
    const look_places = numbers(cells);
    const merged = Array.from({ length: merges }, () => numbers(5));
    const named_lengths = numbers(looks + locales + unknown);
    const general = [...new Uint16Array(bytes.buffer, at, cells)];
    at += 2 * cells;
    const kinds = [...bytes.subarray(at, at + cells)];
    at += 2 * cells;
    const text = new TextDecoder().decode(bytes.subarray(at, at + utf8));

    let next = shown;
    const named = named_lengths.map((length) => text.slice(next, (next += length)));
    const painted = named.slice(0, looks).map((look) => JSON.parse(look));
    panes.push({
      texts: ends.map((end, cell) => text.slice(ends[cell - 1] ?? 0, end)),
      values,
      kinds,
      merged,
      looks: look_places.map((place) => painted[place]),
      locales: general.map((place) => (place === 0 ? undefined : named[looks + place - 1])),
      unknown: named.slice(looks + locales),
    });
  }
  return panes;
}

it("shows each pane of a grid in one answer", async () => {
  const engine = await createEngine();
  const store = new engine.CellStore();
  const sheet = store.addSheet(3, 9);
  store.setSheetName(sheet, "s1", "Data");
  const euro = store.styleNumber('{"numberFormat":{"code":"0.00 €"}}');
  store.setNumber(sheet, 0, 0, 1234.5, 0);
  store.setNumber(sheet, 0, 1, 2, euro);
  store.setString(sheet, 1, 0, "Käse 🧀", 0);
  store.setString(sheet, 1, 1, "link", 0);
  store.setString(sheet, 3, 0, "merged", 0);
  store.changeObjects(
    JSON.stringify([
      {
        type: "link",
        sheetId: "s1",
        put: { id: "l1", areas: ["B2"], target: { web: "https://example.com" } },
      },
      { type: "merge", sheetId: "s1", put: { id: "m1", area: "A4:B5" } },
    ]),
    false,
  );

  const reader = new engine.GridReader();
  const parts = Uint32Array.of(2, 2, 1, 0, 0, 1, 1, 1, 4, 1);
  for (const frame of ["first", "second"]) {
    const [cells, covered] = decoded(store.view(reader, "s1", parts, new Uint32Array()));
    expect(cells?.texts, frame).toEqual(["Käse 🧀", "link", "1234.5", "2.00 €"]);
    expect(cells?.kinds).toEqual([2, 2, 1, 1]);
    expect(cells?.values).toEqual([0, 0, 1234.5, 2]);
    expect(cells?.locales).toEqual([undefined, undefined, "", undefined]);
    expect(cells?.unknown).toEqual([]);
    expect(cells?.looks[1]).not.toEqual(cells?.looks[0]);
    expect(cells?.looks[3]).toEqual(JSON.parse(store.paintedStylesAsJson([euro], []))[0]);

    // B5 lies in the merge, whose first cell A4 is outside of this pane.
    expect(covered?.texts).toEqual(["", "merged"]);
    expect(covered?.merged).toEqual([[3, 0, 4, 1, 1]]);
  }

  // No row at all, and one after the last of the sheet.
  const edges = store.view(
    reader,
    "s1",
    Uint32Array.of(0, 2, 0, 1, 1, 1, 20, 0),
    new Uint32Array(),
  );
  expect(decoded(edges).map(({ kinds }) => kinds)).toEqual([[], [0]]);
  expect(() => store.view(reader, "s9", parts, new Uint32Array())).toThrow('"s9"');
  expect(() => store.view(reader, "s1", parts.subarray(0, 3), new Uint32Array())).toThrow(
    "malformed",
  );
  reader.free();
  store.free();
});
