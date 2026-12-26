import { beforeAll, describe, expect, it } from "bun:test";

import {
  initSheetwrite,
  type SheetSnapshot,
  type WorkbookSnapshot,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import {
  book,
  cellsOf,
  collectWarnings,
  editParts,
  fixture,
  partNames,
  partText,
  range,
  sheet,
} from "./workbook-fixtures.js";

/** Excel writes quotes only around the names of sheets that need them. */
const as_excel = (xml: string): string => xml.replaceAll(/(?<=[,>])&apos;(\w+)&apos;!/gu, "$1!");

/** The hidden names of `bytes` that mark cells, each with its text. */
function marks_in(bytes: Uint8Array): { name: string; text: string }[] {
  const names = as_excel(partText(bytes, "xl/workbook.xml")).matchAll(
    /<definedName name="(_sheetwrite_marks_[^"]+)" hidden="1">([^<]*)<\/definedName>/gu,
  );
  return [...names].map(([, name = "", text = ""]) => ({ name, text }));
}

/** `bytes` as another program saves them, with `workbook` changed as that program does. */
function saved_by_another(
  bytes: Uint8Array,
  workbook: (xml: string) => string = (xml) => xml,
): Uint8Array {
  const hidden = partNames(bytes).filter((name) => /worksheets\/sheet\d+\.xml$/u.test(name)).length;
  return editParts(bytes, {
    [`xl/worksheets/sheet${hidden}.xml`]: (xml) =>
      xml.replace('defaultRowHeight="15"/>', 'defaultRowHeight="15" customHeight="0"/>'),
    "xl/workbook.xml": (xml) => workbook(as_excel(xml)),
  });
}

async function read(bytes: Uint8Array): Promise<{
  workbook: WorkbookSnapshot;
  warnings: XlsxWorkbookWarning[];
  lost: string[];
}> {
  const { warnings, onWarning: on_warning } = collectWarnings();
  const workbook = await backend.fromXlsxWorkbook(bytes, { onWarning: on_warning });
  return { workbook, warnings, lost: warnings.flatMap((warning) => warning.lost ?? []) };
}

const LONG_LIST = Array.from({ length: 40 }, (_, at) => `Long city name ${at + 1}`);

/** Column B has a key and a language. `B2:C3` and `E5` are locked, and `C2:C4` has a rule that no file can hold. */
function orders(extra: Partial<SheetSnapshot> = {}): SheetSnapshot {
  const plain = (letter: string, at: number) => ({
    key: `column${at + 1}`,
    header: letter,
    width: 75,
  });
  return sheet("s", "Orders", [["a", "b", "c", "d", "e"], [1], [2], [3], [4]], {
    rowCount: 10,
    columns: [
      plain("A", 0),
      { key: "amount", header: "Amount", width: 75, numberLocale: "de-DE" },
      plain("C", 2),
      plain("D", 3),
      plain("E", 4),
    ],
    protectedRanges: [
      { id: "sums", label: "Sums", ranges: [range("s", 1, 1, 2, 2), range("s", 4, 4)] },
    ],
    validationRules: [
      {
        id: "cities",
        range: range("s", 1, 2, 3, 2),
        condition: { kind: "list", values: LONG_LIST },
        policy: "reject",
      },
    ],
    ...extra,
  });
}

const keys_of = ({ columns }: SheetSnapshot) =>
  columns.flatMap(({ key, numberLocale: locale }, at) =>
    key === `column${at + 1}` ? [] : [[at, key, locale]],
  );

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("marks of Sheetwrite's own data", () => {
  it("are hidden names, and no names of the document", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    expect(marks_in(written).map(({ text }) => text)).toEqual([
      "Orders!$B:$B,Orders!$B$2:$C$3,Orders!$E$5:$E$5,Orders!$C$2:$C$4",
    ]);

    const { workbook, warnings } = await read(written);
    expect(workbook.workbook.namedRanges).toBeUndefined();
    expect(warnings).toEqual([]);
  });

  it("hold at most 80 areas each, which Excel can save under any sheet name", async () => {
    const longest_name = `a${"'".repeat(29)}b`;
    const locks = Array.from({ length: 200 }, (_, row) => ({
      id: `lock${String(row).padStart(3, "0")}`,
      ranges: [range("s", 1_048_000 + row, 0, 1_048_000 + row, 2)],
    }));
    const source = book([
      sheet("s", longest_name, [["a", "b", "c"]], { rowCount: 1_048_576, protectedRanges: locks }),
    ]);
    const written = await backend.toXlsxWorkbook(source);

    // The keys of the three columns, too.
    const marks = marks_in(written).map(({ text }) => text.replaceAll("&apos;", "'"));
    expect(marks.map((text) => text.match(/![$]/gu)?.length)).toEqual([80, 80, 43]);
    for (const text of marks) expect(text.length).toBeLessThanOrEqual(8_191);

    const { workbook, lost } = await read(saved_by_another(written));
    expect(workbook.sheets[0]?.protectedRanges).toEqual(locks);
    expect(lost).toEqual([]);
  });

  it("take locks, keys, languages and rules along when rows and columns were inserted", async () => {
    const written = await backend.toXlsxWorkbook(
      book([orders({ sortKeys: [{ col: 1, ascending: false }] })]),
    );
    // A row and a column before everything, as Excel moves the areas.
    const moved = saved_by_another(written, (xml) =>
      xml.replace(
        "Orders!$B:$B,Orders!$B$2:$C$3,Orders!$E$5:$E$5,Orders!$C$2:$C$4",
        "Orders!$C:$C,Orders!$C$3:$D$4,Orders!$F$6,Orders!$D$3:$D$5",
      ),
    );

    const { workbook, warnings } = await read(moved);
    const [read_orders] = workbook.sheets;
    expect(read_orders && keys_of(read_orders)).toEqual([[2, "amount", "de-DE"]]);
    expect(read_orders?.protectedRanges).toEqual([
      { id: "sums", label: "Sums", ranges: [range("s", 2, 2, 3, 3), range("s", 5, 5)] },
    ]);
    expect(read_orders?.validationRules).toMatchObject([
      { id: "cities", range: range("s", 2, 3, 4, 3) },
    ]);
    expect(read_orders?.sortKeys).toEqual([{ col: 2, ascending: false }]);
    expect(warnings).toEqual([]);
  });

  it("keep the key of a column that looks like a new column's", async () => {
    const amounts = sheet("s", "Orders", [["a", "b", "c"]]);
    amounts.columns = [
      { key: "column1", header: "A", width: 75 },
      { key: "column2", header: "Amount", width: 75 },
      { key: "column3", header: "C", width: 75 },
    ];
    const written = await backend.toXlsxWorkbook(book([amounts]));
    for (const [place, keys] of [
      // A column was inserted before it.
      ["$C:$C", ["column1", "column2_2", "column2"]],
      // It was cut to the left.
      ["$A:$A", ["column2", "column2_2", "column3"]],
    ] as const) {
      const { workbook, lost } = await read(
        saved_by_another(written, (xml) => xml.replace("Orders!$B:$B", `Orders!${place}`)),
      );
      const columns = workbook.sheets[0]?.columns ?? [];
      expect(columns.map(({ key }) => key)).toEqual([...keys]);
      expect(columns.find(({ key }) => key === "column2")?.header).toBe("Amount");
      expect(lost).toEqual([]);
    }
  });

  it("name a lock whose cells were deleted, and keep the rest of it", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    for (const gone of ["Orders!#REF!", "#REF!"]) {
      const { workbook, lost } = await read(
        saved_by_another(written, (xml) => xml.replace("Orders!$B$2:$C$3", gone)),
      );
      expect(workbook.sheets[0]?.protectedRanges).toEqual([
        { id: "sums", label: "Sums", ranges: [range("s", 4, 4)] },
      ]);
      expect(lost).toEqual(["Protection: Orders: Sums (B2:C3)"]);
    }
  });

  it("leave locks at their old places with a warning when the names are gone or don't fit", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    for (const broken of [
      (xml: string) => xml.replace(/<definedNames>.*<\/definedNames>/su, ""),
      (xml: string) => xml.replace("Orders!$B:$B,", ""),
    ]) {
      const { workbook, lost } = await read(saved_by_another(written, broken));
      expect(workbook.sheets[0]?.protectedRanges).toMatchObject([{ id: "sums" }]);
      expect(lost).toEqual(["Protection may be on other cells now: Orders: Sums (B2:C3, E5:E5)"]);
    }
  });

  it("follow a lock that was cut to another sheet", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) => xml.replace("Orders!$B$2:$C$3", "Other!$A$1:$B$2")),
    );
    expect(workbook.sheets.map(({ protectedRanges }) => protectedRanges)).toEqual([
      [{ id: "sums", label: "Sums", ranges: [range("s", 4, 4)] }],
      [{ id: "sums", label: "Sums", ranges: [range("t", 0, 0, 1, 1)] }],
    ]);
    expect(lost).toEqual([]);
  });

  it("find a sheet that was renamed and moved", async () => {
    const written = await backend.toXlsxWorkbook(book([sheet("t", "Other", [["x"]]), orders()]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) => {
        const renamed = xml.replaceAll("Orders", "Sales");
        const [first = "", second = ""] = renamed.match(/<sheet [^>]*>/gu) ?? [];
        return renamed.replace(`${first}${second}`, `${second}${first}`);
      }),
    );
    expect(workbook.sheets.map(({ id, name }) => [id, name])).toEqual([
      ["s", "Sales"],
      ["t", "Other"],
    ]);
    expect(workbook.sheets[0]?.protectedRanges).toHaveLength(1);
    expect(lost).toEqual([]);
  });

  it("lock the copy of a sheet, too, as Sheetwrite's own copy does", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const [mark] = marks_in(written);
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) =>
        xml
          .replace('<sheet name="Other"', '<sheet name="Orders (2)"')
          .replace(
            "</definedNames>",
            `<definedName name="${mark?.name}" localSheetId="1" hidden="1">${mark?.text.replaceAll("Orders!", "'Orders (2)'!")}</definedName></definedNames>`,
          ),
      ),
    );
    const [original, copy] = workbook.sheets;
    expect(copy?.name).toBe("Orders (2)");
    expect(copy?.protectedRanges).toEqual([
      {
        id: "sums",
        label: "Sums",
        ranges: [range(copy?.id ?? "", 1, 1, 2, 2), range(copy?.id ?? "", 4, 4)],
      },
    ]);
    expect(copy && keys_of(copy)).toEqual([[1, "amount", "de-DE"]]);
    expect(original?.protectedRanges).toHaveLength(1);
    expect(lost).toEqual([]);
  });

  it("name the locks of a sheet that somebody moved to another workbook", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const { workbook, lost } = await read(
      // Excel leaves the name behind, as a link to the other workbook.
      saved_by_another(written, (xml) =>
        xml.replace(/<sheet name="Orders"[^>]*>/u, "").replaceAll("Orders!", "[1]Orders!"),
      ),
    );
    expect(workbook.sheets.map(({ name, protectedRanges: locks }) => [name, locks])).toEqual([
      ["Other", undefined],
    ]);
    expect(lost).toEqual(["Protection: Orders: Sums (B2:C3, E5:E5)"]);
  });

  it("give a new sheet at the place of a deleted one nothing of it", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) =>
        xml
          .replace('<sheet name="Orders"', '<sheet name="New"')
          .replaceAll(/Orders!\$[^,<]*/gu, "#REF!"),
      ),
    );
    expect(workbook.sheets[0]?.protectedRanges).toBeUndefined();
    expect(lost).toEqual(["Protection: Orders: Sums (B2:C3, E5:E5)"]);
  });
  /**
   * Excel 16 changed the file that Sheetwrite wrote: 90 locks of one cell, one of `B2:D5` and `F10`,
   * and a key for each column. Each cell holds its old address, so a lock shows whether it's right.
   */
  describe("in files that Excel has changed", () => {
    const read_fixture = async (name: string) => {
      const { workbook, lost } = await read(await fixture(name));
      const sheets = workbook.sheets.map((one, index) => {
        const texts = new Map(
          cellsOf(workbook, index).map(({ row, col, value }) => [
            `${row},${col}`,
            value.kind === "literal" ? value.value : null,
          ]),
        );
        const text_at = ({ row, col }: { row: number; col: number }) => texts.get(`${row},${col}`);
        const locks = (one.protectedRanges ?? []).map(({ label, ranges }) => [
          label,
          ...ranges.map(({ start, end }) => `${text_at(start)}:${text_at(end)}`),
        ]);
        const keys = one.columns.flatMap(({ key }, col) =>
          key.startsWith("key-")
            ? [`${text_at({ row: 0, col }) ?? text_at({ row: 1, col })} ${key}`]
            : [],
        );
        return { name: one.name, locks, keys };
      });
      return { sheets, lost };
    };
    const cell_locks = Array.from({ length: 90 }, (_, at) => {
      const cell = `${"ABCDEFGH"[at % 8]}${11 + Math.floor(at / 8)}`;
      return [`Cell ${at}`, `${cell}:${cell}`];
    });
    const all_locks = [["Block", "B2:D5", "F10:F10"], ...cell_locks].sort();
    const all_keys = [..."ABCDEFGH"].map((letter) => `${letter}1 key-${letter}`);

    it("follows a row and two columns that were inserted", async () => {
      const { sheets, lost } = await read_fixture("excel-inserted-between-marks.xlsx");
      const [changed] = sheets;
      expect(changed?.locks.sort()).toEqual(all_locks);
      expect(changed?.keys).toEqual(all_keys);
      expect(lost).toEqual([]);
    });

    it("locks a copied sheet as the one it comes from", async () => {
      const { sheets, lost } = await read_fixture("excel-copied-sheet-with-marks.xlsx");
      const orders_and_copy = sheets.filter(({ name }) => name.startsWith("Orders"));
      expect(orders_and_copy.map(({ name }) => name)).toEqual(["Orders", "Orders (2)"]);
      for (const { locks, keys } of orders_and_copy) {
        expect(locks.sort()).toEqual(all_locks);
        expect(keys).toEqual(all_keys);
      }
      expect(lost).toEqual([]);
    });
  });

  it("name a deleted lock also on a sheet that was renamed", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) =>
        xml.replaceAll("Orders", "Sales").replace("Sales!$B$2:$C$3", "Sales!#REF!"),
      ),
    );
    expect(workbook.sheets[0]).toMatchObject({ id: "s", name: "Sales" });
    expect(lost).toEqual(["Protection: Orders: Sums (B2:C3)"]);
  });

  it("know a renamed sheet by its columns, also when another one has its old name", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) =>
        xml
          .replaceAll("Orders", "Archive")
          .replace('<sheet name="Other"', '<sheet name="Orders"')
          .replaceAll("Other!", "Orders!"),
      ),
    );
    const [archive, other] = workbook.sheets;
    expect(archive).toMatchObject({
      id: "s",
      name: "Archive",
      validationRules: [{ id: "cities" }],
    });
    expect(archive && keys_of(archive)).toEqual([[1, "amount", "de-DE"]]);
    expect(other).toMatchObject({ id: "t", name: "Orders" });
    expect(other?.protectedRanges).toBeUndefined();
    expect(lost).toEqual([]);
  });

  it("know two sheets that swapped their names", async () => {
    const prices = orders({ id: "p", name: "Prices", protectedRanges: [], validationRules: [] });
    const written = await backend.toXlsxWorkbook(book([orders(), prices]));
    const { workbook } = await read(
      saved_by_another(written, (xml) =>
        xml
          .replaceAll("Orders", "Third")
          .replaceAll("Prices", "Orders")
          .replaceAll("Third", "Prices"),
      ),
    );
    expect(workbook.sheets.map(({ id, name }) => [id, name])).toEqual([
      ["s", "Prices"],
      ["p", "Orders"],
    ]);
  });

  it("keep a renderer when something else has moved", async () => {
    const with_renderer = sheet("t", "Other", [["x"]]);
    with_renderer.columns = [{ key: "column1", header: "A", width: 75, renderer: "stars" }];
    const written = await backend.toXlsxWorkbook(book([orders(), with_renderer]));
    const { workbook } = await read(
      saved_by_another(written, (xml) => xml.replace("Orders!$E$5:$E$5", "Orders!$E$6")),
    );
    expect(workbook.sheets[1]?.columns[0]?.renderer).toBe("stars");
  });

  it("follow a long list that was cut to another sheet, and leave its old sheet as it is", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) => xml.replace("Orders!$C$2:$C$4", "Other!$D$1:$D$3")),
    );
    const [home, other] = workbook.sheets;
    expect(home).toMatchObject({ id: "s", protectedRanges: [{ id: "sums" }] });
    expect(home?.validationRules).toBeUndefined();
    expect(other?.validationRules).toMatchObject([
      { id: "cities", range: range("t", 0, 3, 2, 3), condition: { values: LONG_LIST } },
    ]);
    expect(lost).toEqual([]);
  });

  it("don't name a lock as lost that was cut away before its sheet was deleted", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) =>
        xml
          .replace(/<sheet name="Orders"[^>]*>/u, "")
          .replace("Orders!$B$2:$C$3", "Other!$A$1:$B$2")
          .replaceAll(/Orders!\$[^,<]*/gu, "#REF!"),
      ),
    );
    expect(workbook.sheets[0]?.protectedRanges).toMatchObject([
      { id: "sums", ranges: [range("t", 0, 0, 1, 1)] },
    ]);
    expect(lost).toEqual(["Protection: Orders: Sums (E5:E5)"]);
  });

  it("say so when the marks of a copied sheet don't fit", async () => {
    const written = await backend.toXlsxWorkbook(book([orders(), sheet("t", "Other", [["x"]])]));
    const [mark] = marks_in(written);
    const { lost } = await read(
      saved_by_another(written, (xml) =>
        xml
          .replace('<sheet name="Other"', '<sheet name="Orders (2)"')
          .replace(
            "</definedNames>",
            `<definedName name="${mark?.name}" localSheetId="1" hidden="1">'Orders (2)'!$B:$B</definedName></definedNames>`,
          ),
      ),
    );
    expect(lost).toEqual(["Protected ranges and column keys of the copied sheet Orders (2)"]);
  });

  it("warn instead of failing when the hidden sheet is damaged", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    const marks = /&quot;marks&quot;:\{.*?\]\},/su;
    const parts = partNames(written).filter((name) => /sharedStrings|sheet2\.xml/u.test(name));
    for (const damaged of [
      "&quot;marks&quot;:null,",
      "&quot;marks&quot;:[1],",
      "&quot;marks&quot;:{&quot;a&quot;:7},",
    ]) {
      const edits = Object.fromEntries(
        parts.map((name) => [name, (xml: string) => xml.replace(marks, damaged)]),
      );
      const { workbook, lost } = await read(saved_by_another(editParts(written, edits)));
      expect(workbook.sheets[0]?.protectedRanges).toMatchObject([{ id: "sums" }]);
      expect(lost).toContain("Protection may be on other cells now: Orders: Sums (B2:C3, E5:E5)");
    }
  });

  it("say so when the hidden sheet is gone", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    const hidden = editParts(written, {
      "xl/worksheets/sheet2.xml": (xml) =>
        xml.replace(/<sheetData>.*<\/sheetData>/su, "<sheetData/>"),
    });
    const { workbook, lost } = await read(hidden);
    expect(workbook.sheets[0]?.protectedRanges).toBeUndefined();
    expect(lost).toEqual(["Protected ranges and column keys"]);
  });
  it("say so when a sheet brings the marks of another workbook", async () => {
    const written = await backend.toXlsxWorkbook(book([orders()]));
    const { workbook, lost } = await read(
      saved_by_another(written, (xml) =>
        xml.replace(
          "</definedNames>",
          '<definedName name="_sheetwrite_marks_0123456789abcdef_1" hidden="1">Orders!$A$1</definedName></definedNames>',
        ),
      ),
    );
    expect(workbook.sheets[0]?.protectedRanges).toHaveLength(1);
    expect(workbook.workbook.namedRanges).toBeUndefined();
    expect(lost).toEqual(["Protected ranges and column keys of a sheet from another workbook"]);
  });
});
