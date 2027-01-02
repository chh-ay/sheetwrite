import { beforeAll, expect, it } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";

import {
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
  withXlsxFormulaEngine,
} from "@sheetwrite/core";

import {
  generateConformanceEvidence,
  readFormulaInventory,
} from "../../../scripts/conformance/generate.js";
import { exportWorkbookFormulas, workbookFormulaSources } from "../src/formula.js";
import { xlsxAddon } from "../src/index.js";
import { decodePredefinedEntities, escapeXml } from "../src/xml.js";

/** Formula text as XML; an apostrophe stands for itself in it. */
const formula_xml = (text: string): string => escapeXml(text).replaceAll("&apos;", "'");
import { EXCEL_METADATA_PARTS, rawXlsx, worksheet } from "./raw-opc.js";
import {
  book,
  editParts,
  formula,
  partText,
  sheet,
  sheetNamed,
  valuesOf,
} from "./workbook-fixtures.js";

const INVENTORY_PATH = new URL(
  "../../../test/conformance/formula-contract.inventory.json",
  import.meta.url,
).pathname;
const INVENTORY = (await Bun.file(INVENTORY_PATH).json()) as {
  functions: { canonical: string; contractStatus: string; signature: string }[];
  signatureProfiles: Record<string, { arguments: { required: boolean; repeat: string }[] }>;
};

/** A call of `name` with the fewest arguments Excel takes, each `A1`: a required pair counts two. */
function fewest_arguments_call(name: string, signature: string): string {
  const count = (INVENTORY.signatureProfiles[signature]?.arguments ?? []).reduce(
    (total, argument) => total + (argument.required ? (argument.repeat === "paired" ? 2 : 1) : 0),
    0,
  );
  return `=${name}(${Array.from({ length: count }, () => "A1").join(",")})`;
}

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const column = (sources: readonly string[]) => sources.map((src) => [formula(src)]);

it("writes a name that is spelled like a function without the function's mark", async () => {
  const sources = ["=MAX(Rate,1)", "=IF(TRUE,Year,0)", "=SUM(MAP(A1:A2,ABS))"];
  const saved = await toXlsxWorkbook(
    book([sheet("s", "Sheet1", column(sources))], {
      namedRanges: [
        { name: "Rate", formula: "=100" },
        { name: "Year", formula: "=7", scope: "s" },
      ],
    }),
  );

  const xml = partText(saved, "xl/worksheets/sheet1.xml");
  expect(xml).toContain(">MAX(Rate,1)</f>");
  expect(xml).toContain(">IF(TRUE,Year,0)</f>");
  expect(xml).toContain("_xlfn.MAP(A1:A2,_xleta.ABS))</f>");

  // Sheetwrite 0.8 and older wrote the mark there too, and Excel shows #VALUE!.
  const older = editParts(saved, {
    "xl/worksheets/sheet1.xml": (text) => text.replace("MAX(Rate,1)", "MAX(_xleta.Rate,1)"),
  });
  expect(valuesOf(await fromXlsxWorkbook(older))).toEqual(sources.map((src) => formula(src)));
});

it("round-trips every required function source and writes Excel's native spellings", async () => {
  // [editor source, native OOXML text]; an empty native text is only checked by the round trip.
  const cases: [string, string][] = [
    // LET needs names, which its own case below gives it.
    ...INVENTORY.functions
      .filter((entry) => entry.contractStatus === "required-supported" && entry.canonical !== "LET")
      .map((entry): [string, string] => [
        fewest_arguments_call(entry.canonical, entry.signature),
        "",
      ]),
    ["={1,2;3,4}", ""],
    ["=SUM({1,2,3})", ""],
    ['={"A1",TRUE,#N/A}', ""],
    ["=LET(x,1,x+1)", "_xlfn.LET(_xlpm.x,1,_xlpm.x+1)"],
    ["=LAMBDA(v,v+1)(2)", "_xlfn.LAMBDA(_xlpm.v,_xlpm.v+1)(2)"],
    ["=XLOOKUP(1,A1:A3,B1:B3)", "_xlfn.XLOOKUP(1,A1:A3,B1:B3)"],
    ["=FILTER(A1:A3,A1:A3>0)", "_xlfn._xlws.FILTER(A1:A3,A1:A3>0)"],
    ["=SORT(A1:A3)", "_xlfn._xlws.SORT(A1:A3)"],
    [
      "=LET(x,'_xlfn.Sheet'!A1,\"_xlfn.LET(_xlpm.x)\"&x)",
      "_xlfn.LET(_xlpm.x,'_xlfn.Sheet'!A1,\"_xlfn.LET(_xlpm.x)\"&_xlpm.x)",
    ],
    // Spill references use Excel's ANCHORARRAY; the quoted text is not a reference and keeps its `#`.
    ["=SUM(A1#)", "SUM(_xlfn.ANCHORARRAY(A1))"],
    ["='My Sheet'!$B$2#", "_xlfn.ANCHORARRAY('My Sheet'!$B$2)"],
    ['=LEN("A1#")&C3#', 'LEN("A1#")&_xlfn.ANCHORARRAY(C3)'],
  ];
  const sources = cases.map(([source]) => source);
  expect(new Set(sources).size).toBe(sources.length);
  const encoded = await toXlsxWorkbook(book([sheet("formula", "Formula Source", column(sources))]));

  const native = partText(encoded, "xl/worksheets/sheet1.xml");
  for (const [, expected] of cases) {
    // An array result such as FILTER's is written as `<f t="array" ref="…">`.
    if (expected) expect(native).toContain(`>${formula_xml(expected)}</f>`);
  }
  expect(valuesOf(await fromXlsxWorkbook(encoded))).toEqual(sources.map(formula));
});

// Export skips the engine for plain sources (references, numbers, text and
// operators). Every formula the conformance corpus and the XLSX fixtures hold,
// and the table, name and intersection forms the skip must leave to the
// engine, gets the same spelling from that path as from the engine.
it("spells plain export formulas as the engine does", async () => {
  const sources = new Set<string>([
    "=A1+B1",
    "='My Sheet'!$A$1:$B$2*2",
    "=Sheet1!A1 B2:B4",
    '="a(b)#[c]"&A1',
    "=1.5E+3%-.5",
    "=Table1[@Amount]",
    "=[@Amount]*2",
    "=Table1[[#This Row],[Amount]]",
    "=@A1:A3",
    "=A1#",
    "=Rate*2",
    "=LET(x,1,x)",
    "=LOG10(A1)",
    "=A1:INDEX(B:B,2)",
    "=[Budget.xlsx]Annual!C10",
    "={1,2;3,4}",
    "=TRUE",
    "=12345678901234567890123456789x",
  ]);
  const { corpus } = generateConformanceEvidence(await readFormulaInventory(INVENTORY_PATH));
  const collect = (value: unknown): void => {
    if (typeof value === "string" && value.startsWith("=")) sources.add(value);
    else if (value && typeof value === "object") Object.values(value).forEach(collect);
  };
  collect(corpus.cases);
  const fixtures = new URL("./fixtures/", import.meta.url);
  for (const name of readdirSync(fixtures).filter((file) => /\.xls[xm]$/.test(file))) {
    const snapshot = await fromXlsxWorkbook(readFileSync(new URL(name, fixtures))).catch(
      (error: unknown) => {
        if (
          error instanceof Error &&
          error.name !== "SheetwriteError" &&
          error.name !== "XlsxResourceError"
        ) {
          throw error;
        }
        return undefined;
      },
    );
    const held = snapshot ? workbookFormulaSources(snapshot).values() : [];
    for (const table_sources of held) for (const source of table_sources) sources.add(source);
  }
  expect(sources.size).toBeGreaterThan(1_000);

  const all = [...sources];
  const { formulas: spelled } = await exportWorkbookFormulas(
    book([sheet("all", "All", column(all))]),
  );
  const engine = await withXlsxFormulaEngine((formulas) => formulas.convert(all, "export"));
  expect(all.map((source) => spelled.get("")?.get(source))).toEqual(engine);
});

/**
 * Sheet `Data` as Excel 16.0.20625 saved it: A1:A5 hold 1 to 5 and C3:C5 1
 * to 3, H1:H7, J1 and K1 hold the range operator and trim references, with
 * Excel's cached values, and the name `Trimmed` holds a trim reference.
 */
const EXCEL_RANGE_CELLS =
  '<row r="1"><c r="A1"><v>1</v></c><c r="H1"><f>SUM(A1:A2:A3)</f><v>6</v></c><c r="J1" cm="1"><f t="array" ref="J1:J3">_xlfn._TRO_ALL(C1:C8)</f><v>1</v></c><c r="K1" cm="1"><f t="array" ref="K1:K3">A1:A2:A3</f><v>1</v></c></row>' +
  '<row r="2"><c r="A2"><v>2</v></c><c r="H2"><f>SUM(A1:INDEX(A1:A5,3))</f><v>6</v></c><c r="J2"><v>2</v></c><c r="K2"><v>2</v></c></row>' +
  '<row r="3"><c r="A3"><v>3</v></c><c r="C3"><v>1</v></c><c r="H3"><f>ROWS(_xlfn._TRO_TRAILING(C1:C8))</f><v>5</v></c><c r="J3"><v>3</v></c><c r="K3"><v>3</v></c></row>' +
  '<row r="4"><c r="A4"><v>4</v></c><c r="C4"><v>2</v></c><c r="H4"><f>SUM(_xlfn._TRO_ALL(C:C))</f><v>6</v></c></row>' +
  '<row r="5"><c r="A5"><v>5</v></c><c r="C5"><v>3</v></c><c r="H5"><f>COUNTIF(_xlfn._TRO_LEADING(C1:C8),"&gt;1")</f><v>2</v></c></row>' +
  '<row r="6"><c r="H6"><f>SUM(Trimmed)</f><v>6</v></c></row>' +
  '<row r="7"><c r="H7"><f>ROWS(_xlfn._TRO_TRAILING(C1:C4):C8)</f><v>8</v></c></row>';
const EXCEL_RANGE_NAME =
  '<definedName name="Trimmed">_xlfn._TRO_TRAILING(Data!$C$1:$C$8)</definedName>';

/** Each `<f>` of `xml` as its attributes and its text with XML entities decoded. */
const formula_elements = (xml: string) =>
  [...xml.matchAll(/<f([^>]*)>([^<]*)<\/f>/gu)].map(
    ([, attributes, text]) => `${attributes}>${decodePredefinedEntities(text ?? "")}`,
  );

it("reads Excel's range operators and trim references as Excel shows them, and writes them back as Excel stores them", async () => {
  const decoded = await fromXlsxWorkbook(
    rawXlsx({
      sheets: [{ name: "Data", xml: worksheet(`<sheetData>${EXCEL_RANGE_CELLS}</sheetData>`) }],
      workbookExtra: `<definedNames>${EXCEL_RANGE_NAME}</definedNames>`,
      ...EXCEL_METADATA_PARTS,
    }),
  );
  // The formula bar of Excel 16.0.20625 shows these sources.
  const shown = [
    "=SUM(A1:A2:A3)",
    "=SUM(A1:INDEX(A1:A5,3))",
    "=ROWS(C1:.C8)",
    "=SUM(C.:.C)",
    '=COUNTIF(C1.:C8,">1")',
    "=SUM(Trimmed)",
    "=ROWS(C1:.C4:C8)",
  ];
  const sources = valuesOf(decoded).flatMap((value) =>
    value.kind === "formula" ? [value.src] : [],
  );
  expect(sources).toEqual([...shown.slice(0, 1), "=C1.:.C8", "=A1:A2:A3", ...shown.slice(1)]);
  expect(decoded.workbook.namedRanges).toEqual([{ name: "Trimmed", formula: "=Data!$C$1:.$C$8" }]);

  const store = SheetwriteStore.fromSnapshot(decoded);
  const sheet_id = sheetNamed(decoded, "Data").id;
  const value_at = (row: number, col: number) =>
    store.getCell({ sheet: sheet_id, row, col }).resolved;
  expect(shown.map((_, row) => value_at(row, 7))).toEqual([6, 6, 5, 6, 2, 6, 8]);
  expect([0, 1, 2].map((row) => [value_at(row, 9), value_at(row, 10)])).toEqual([
    [1, 1],
    [2, 2],
    [3, 3],
  ]);
  const encoded = await toXlsxWorkbook(store);
  store.dispose();
  expect(formula_elements(partText(encoded, "xl/worksheets/sheet1.xml"))).toEqual(
    formula_elements(EXCEL_RANGE_CELLS),
  );
  expect(partText(encoded, "xl/workbook.xml")).toContain(EXCEL_RANGE_NAME);
});

it("converts empty and Unicode batches without shifting changed formula positions", async () => {
  const sources = ['="😀"', "=IFNA(1,2)", "", "='😀'!A1#"];
  const exported = ['="😀"', "=_xlfn.IFNA(1,2)", "", "=_xlfn.ANCHORARRAY('😀'!A1)"];
  await withXlsxFormulaEngine((engine) => {
    expect(engine.convert([], "export")).toEqual([]);
    expect(engine.convert(["", "=A1+B1", '="😀"', ""], "export")).toEqual([
      "",
      "=A1+B1",
      '="😀"',
      "",
    ]);
    expect(engine.convert(sources, "export")).toEqual(exported);
    expect(engine.convert(exported, "import")).toEqual(sources);
  });
});

it("strips prefixes after expanding shared formulas without shifting local names", async () => {
  const encoded = rawXlsx({
    sheets: [
      {
        xml: worksheet(`<sheetData>
          <row r="1"><c r="B1"><f t="shared" si="0" ref="B1:B2">_xlfn.LET(_xlpm.x,A1,_xlfn.LAMBDA(_xlpm.v,_xlpm.v+_xlpm.x)(2))</f></c></row>
          <row r="2"><c r="B2"><f t="shared" si="0"/></c></row>
        </sheetData>`),
      },
    ],
  });
  expect(valuesOf(await fromXlsxWorkbook(encoded))).toEqual([
    // Excel shows an `@` before a parameter and before a called LAMBDA's result.
    formula("=@LET(x,A1,LAMBDA(v,@v+x)(2))"),
    formula("=@LET(x,A2,LAMBDA(v,@v+x)(2))"),
  ]);
});

it("writes reference operators as Excel text and recalculates them after import", async () => {
  const sources = [
    "=SUM(Jan:Mar!A1)",
    "=SUM((Jan!A1,Mar!A1))",
    "=SUM(Jan!A1:A3 Jan!A2:A4)",
    "=INDEX((Jan!A1:A4,Feb!A1),1,1,2)",
    "=SUM('Jan:Q1 Close'!A1)",
  ];
  const encoded = await toXlsxWorkbook(
    book(
      [
        sheet("jan", "Jan", [[1], [2], [3], [4]]),
        sheet("feb", "Feb", [[10]]),
        sheet("mar", "Mar", [[100]]),
        sheet("close", "Q1 Close", [[1000]]),
        sheet("summary", "Summary", column(sources)),
      ],
      { activeSheet: "summary" },
    ),
  );
  const summary_xml = partText(encoded, "xl/worksheets/sheet5.xml");
  // INDEX can return a range, which Excel would intersect in a plain `<f>`,
  // so it is written as a dynamic array; the text stays the same.
  for (const source of sources)
    expect(summary_xml).toContain(`>${formula_xml(source.slice(1))}</f>`);

  const decoded = await fromXlsxWorkbook(encoded);
  const summary = sheetNamed(decoded, "Summary");
  expect(valuesOf(decoded, decoded.sheets.indexOf(summary))).toEqual(sources.map(formula));
  const store = SheetwriteStore.fromSnapshot(decoded);
  expect(
    sources.map((_, row) => store.getCell({ sheet: summary.id, row, col: 0 }).resolved),
  ).toEqual([111, 101, 5, 10, 1111]);
  store.dispose();
});
