// Writes `tree-oracle.txt`: generated worksheets and what the TypeScript reader of
// `packages/xlsx` makes of each, under seven sets of limits. `tests/oracle.rs` reads the same
// worksheets with this crate and compares. The file records the reader this crate replaces, so it
// is generated once and kept; run this again only to add cases.
//
//   bun crates/xlsx/tests/fixtures/generate-tree-oracle.ts
//
// The first worksheets come from the generator of `packages/xlsx/test/sheet-rows.test.ts`, copied
// here because the fixture must outlive that test: mostly markup the reader refuses. The rest come
// from `TypedWorksheet`: mostly worksheets it reads. What is recorded per worksheet is the reader's
// typed reading of each row and cell, made with the reader's own functions in the order
// `reader-rows.ts` and `reader-values.ts` call them, before the rules that need the rest of the
// workbook (style records, shared strings, the date system, spills).

import { parseCellRect, parseCellReference } from "../../../../packages/xlsx/src/cell-reference.js";
import { isoDateSerial, MAIN_NAMESPACES } from "../../../../packages/xlsx/src/format.js";
import { displayText, parseUnsigned } from "../../../../packages/xlsx/src/reader-values.js";
import {
  createCodecContext,
  type XlsxCodecContext,
} from "../../../../packages/xlsx/src/resources.js";
import {
  type SheetCell,
  type SheetRow,
  sheetRowFromElement,
} from "../../../../packages/xlsx/src/sheet-rows.js";
import {
  assertXmlRoot,
  decodeXstring,
  parseXml,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  type XmlChildStream,
  xmlLocalName,
} from "../../../../packages/xlsx/src/xml.js";

const ENCODER = new TextEncoder();
const PART = "xl/worksheets/sheet1.xml";
const WORKSHEETS = 1_500;
/** Worksheets of `TypedWorksheet`, whose seeds follow those of `WorksheetText`. */
const TYPED_WORKSHEETS = 700;
const MAX_ROWS = 4;
const MAX_CELLS = 4;
const OUTLINE_LEVEL_MAX = 7;

type Limits = XlsxCodecContext["limits"];

/** The limit sets of `sheet-rows.test.ts`, each with the name the fixture gives it. */
const LIMITS: readonly [string, Partial<Limits>][] = [
  ["default", {}],
  ["depth-4", { maxXmlDepth: 4 }],
  ["depth-5", { maxXmlDepth: 5 }],
  ["depth-6", { maxXmlDepth: 6 }],
  ["attributes-2", { maxXmlAttributesPerElement: 2 }],
  ["text-9", { maxXmlTextBytes: 9 }],
  ["elements-14", { maxXmlElements: 14 }],
];

/** Deterministic PRNG (mulberry32): a failing worksheet comes back from its seed. */
function random_source(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
}

/**
 * Worksheet text in the shapes writers use. Half the worksheets also hold, no  and then, each
 * kind of departure: prefixes, other spacing, character references, commen s, CDATA, ric  text,
 * unknown children, duplicate or broken attributes, mismatched or missing end tags, and an
 * early end.
 */
class WorksheetText {
  readonly #random: () => number;
  readonly #departs: boolean;

  constructor(seed: number) {
    this.#random = random_source(seed);
    this.#departs = this.#chance(0.5);
  }

  worksheet(): string {
    const rows = Array.from({ length: this.#count(MAX_ROWS) }, () => this.#row()).join(
      this.#choose(["", "\n"], [" x ", "<!-- row -->", "<extLst/>"]),
    );
    const xml = `<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1"/><sheetData>${rows}</sheetData></worksheet>`;
    return this.#departs && this.#chance(0.1)
      ? xml.slice(0, Math.floor(this.#random() * xml.length))
      : xml;
  }

  #row(): string {
    const name = this.#choose(["row"], ["x:row", "rowx"]);
    const attributes = this.#attributes([
      "r",
      "s",
      "ht",
      "customHeight",
      "customFormat",
      "hidden",
      "outlineLevel",
      "collapsed",
      "spans",
      "x14ac:dyDescent",
      "x:r",
      "a:b:r",
    ]);
    if (this.#chance(0.1)) return `<${name}${attributes}${this.#self_closing()}>`;
    const cells = Array.from({ length: this.#count(MAX_CELLS) }, () => this.#cell()).join(
      this.#choose(["", "\n  ", "\t"], [" \u00a0", "text", "<!-- c -->"]),
    );
    return `<${name}${attributes}>${cells}${this.#end_tag(name)}`;
  }

  #cell(): string {
    const name = this.#choose(["c"], ["x:c"]);
    const attributes = this.#attributes(["r", "s", "t", "cm", "vm", "x:r", "x:t", "x:cm"]);
    if (this.#chance(0.15)) return `<${name}${attributes}${this.#self_closing()}>`;
    const children = Array.from({ length: this.#count(3) }, () =>
      this.#choose(
        [
          () => this.#text_element("v", ["1", "2.5", "1&amp;2", "_x0041_", "", "a&lt;b&gt;"]),
          () =>
            `<f${this.#attributes(["t", "ref", "si", "ca", "x:si"])}>${this.#pick([
              "SUM(A1:A2)",
              "IF(A1&gt;1,&quot;a&quot;,&quot;b&quot;)",
              "&lt;",
              "",
            ])}</f>`,
          () => `<f${this.#attributes(["t", "ref", "si"])}${this.#self_closing()}>`,
          () => this.#inline(),
        ],
        [
          () => this.#text_element("v", ["&#65;", "<![CDATA[3]]>"]),
          () => "<f>A1&#10;</f>",
          () => "<is><r><t>rich</t></r></is>",
          () => this.#pick(["<extLst/>", "<!-- c -->", "<?pi x?>", "x", "\u00a0"]),
        ],
      )(),
    ).join(this.#choose(["", "", " ", "\n"], ["\u00a0"]));
    return `<${name}${attributes}>${children}${this.#end_tag(name)}`;
  }

  #inline(): string {
    const text = () =>
      this.#choose(
        [
          () => this.#text_element("t", ["text", " a ", "x&amp;y", "_x0041_", "&quot;q&apos;"]),
          () => `<t xml:space="preserve"> kept </t>`,
          () => "<t/>",
        ],
        [
          () => this.#text_element("t", ["&#x1F600;"]),
          () => "<r><t>rich</t></r>",
          () => "<rPh><t>p</t></rPh>",
          () => "<phoneticPr/>",
        ],
      )();
    const runs = this.#chance(0.1) ? `${text()}${text()}` : this.#chance(0.1) ? "" : text();
    return this.#chance(0.05) ? "<is/>" : `<is>${runs}</is>`;
  }

  #text_element(name: string, texts: readonly string[]): string {
    if (this.#chance(0.1)) return `<${name}${this.#self_closing()}>`;
    return `<${name}${this.#attributes(["xml:space"])}>${this.#pick(texts)}${this.#end_tag(name)}`;
  }

  #attributes(names: readonly string[]): string {
    let text = "";
    for (let count = this.#count(4); count > 0; count--) {
      const name = this.#choose(names, ["1bad"]);
      const value = this.#choose(
        ["1", "A1", "B7", "0", "true", "shared", "array", "A1:B2", "", "x&amp;y", "&lt;", "1.5"],
        ["&#10;", "&bogus;", "a&b"],
      );
      const equals = this.#choose(["=", "=", " = ", "\t="], ["\u00a0="]);
      const quote = this.#pick(['"', '"', "'"]);
      const attribute =
        this.#departs && this.#chance(0.02) ? name : `${name}${equals}${quote}${value}${quote}`;
      text += `${this.#choose([" ", " ", "  ", "\n", ""], ["\u00a0"])}${attribute}`;
    }
    return text;
  }

  #self_closing(): string {
    return this.#pick(["/", "/", " /", "/ "]);
  }

  #end_tag(name: string): string {
    return this.#choose([`</${name}>`], [`</${name} >`, "</x>", ""]);
  }

  /** One of `usual`; in a worksheet with departures, now and then one of `departures`. */
  #choose<T>(usual: readonly T[], departures: readonly T[]): T {
    return this.#departs && this.#chance(0.08) ? this.#pick(departures) : this.#pick(usual);
  }

  #count(max: number): number {
    return Math.floor(this.#random() * (max + 1));
  }

  #chance(probability: number): boolean {
    return this.#random() < probability;
  }

  #pick<T>(items: readonly T[]): T {
    const item = items[Math.floor(this.#random() * items.length)];
    if (item === undefined) throw new RangeError("nothing to pick");
    return item;
  }
}

/** A choice among what the reader reads, and what it refuses the worksheet for. */
interface Choice {
  readonly read: readonly string[];
  readonly refused: readonly string[];
}

/** The text of `<v>` by cell type: `n` is a number, `z` a type the format does not have. */
const TYPED_VALUES: Readonly<Record<string, Choice>> = {
  n: {
    read: [
      "1",
      "-2.5",
      "1e3",
      "1E-2",
      ".5",
      "5.",
      " 7 ",
      "0x1F",
      "0b101",
      "0o17",
      "",
      "  ",
      "+3",
      "12345678901234567890",
      "&#49;2",
      "<![CDATA[42]]>",
      "4<!-- c -->2",
    ],
    refused: ["1,5", "Infinity", "NaN", "1e999", "0x", "1 2"],
  },
  s: { read: ["0", "3", " 4 ", "007"], refused: ["x", "", "-1", "1.0"] },
  str: {
    read: ["text", "a&amp;b", "_x000A_line", "_x005F_x000A_", "", "&#x1F600;", "<![CDATA[<b>]]>"],
    refused: [],
  },
  b: { read: ["1", "0", "true", "TRUE", "false", " 1 ", "x", ""], refused: [] },
  e: { read: ["#N/A", "#DIV/0!", "#VALUE!", "oops", ""], refused: [] },
  z: { read: ["1", "2.5", ""], refused: ["x"] },
};
const INLINE_STRINGS = [
  "<is><t>plain</t></is>",
  '<is><t xml:space="preserve"> kept </t></is>',
  "<is><r><t>ri</t></r><r><rPr><b/></rPr><t>ch</t></r></is>",
  '<is><t>a</t><rPh sb="0" eb="1"><t>p</t></rPh><phoneticPr fontId="1"/></is>',
  "<is><t>_x0041__x000A_</t></is>",
  "<is/>",
  "",
  "<is><t>one</t></is><is><t>two</t></is>",
  "<v>9</v><is><t>beside</t></is>",
  "<is><t>before</t></is><v>9</v>",
];
const FORMULAS: Choice = {
  read: [
    "<f>A1+1</f>",
    "<f>IF(A1&gt;1,&quot;a&quot;,&quot;b&quot;)</f>",
    "<f/>",
    '<f t="normal">SUM(A1:A2)</f>',
    '<f t="array" ref="A1:B2">A1:B2*2</f>',
    '<f t="array" ref="nowhere">A1</f>',
    '<f t="shared" si="0" ref="A1:A4">A1*2</f>',
    '<f t="shared" si="0"/>',
    '<f t="shared" si=" 1 "/>',
    '<f t="dataTable" ref="A1:B2" r1="A1"/>',
    '<f t="weird">A1</f>',
    "<f>_x0041_1</f>",
    "<f>A1</f><f>B1</f>",
  ],
  refused: ['<f t="shared"/>', '<f t="shared" si="x">A1</f>'],
};
const COLUMN_LETTERS = ["A", "B", "C", "D", "E"];
const FLAGS = ["1", "1", "true", "TRUE", "0", "false", "yes"];

/**
 * Worksheets whose attributes are of the format, so most are read to the
 * end: every cell type, formulas of every kind, row attributes, and the
 * spellings of a reference and of a number that the reader takes. Four in
 * ten also hold, now and then, a value the reader refuses the worksheet for.
 */
class TypedWorksheet {
  readonly #random: () => number;
  readonly #departs: boolean;

  constructor(seed: number) {
    this.#random = random_source(seed);
    this.#departs = this.#chance(0.4);
  }

  worksheet(): string {
    let row = 0;
    let rows = "";
    for (let count = 1 + this.#below(4); count > 0; count--) {
      row += 1 + (this.#chance(0.2) ? this.#below(3) : 0);
      rows += this.#row(row) + this.#pick(["", "\n", "<!-- row -->"]);
    }
    const dimension = this.#pick(['<dimension ref="A1:E9"/>', "<dimension/>", ""]);
    return `<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">${dimension}<sheetData>${rows}</sheetData></worksheet>`;
  }

  #row(row: number): string {
    const number = this.#choose({
      read: [String(row), String(row), ` ${row} `],
      refused: ["0", "x"],
    });
    const style = this.#choose({ read: ["2"], refused: ["x"] });
    const height = this.#pick(["18.5", "0x12", " 20 ", "0", "tall", ""]);
    const outline = this.#choose({ read: ["0", "2", "7", "1.0", ""], refused: ["8", "-1", "x"] });
    const attributes = [
      this.#chance(0.8) ? ` r="${number}"` : "",
      this.#chance(0.3) ? ` s="${style}" customFormat="${this.#pick(FLAGS)}"` : "",
      this.#chance(0.3) ? ` ht="${height}" customHeight="${this.#pick(FLAGS)}"` : "",
      this.#chance(0.2) ? ` hidden="${this.#pick(FLAGS)}"` : "",
      this.#chance(0.2) ? ` collapsed="${this.#pick(FLAGS)}"` : "",
      this.#chance(0.3) ? ` outlineLevel="${outline}"` : "",
      this.#chance(0.3) ? ' spans="1:5" x14ac:dyDescent="0.25"' : "",
    ].join("");
    if (this.#chance(0.1)) return `<row${attributes}/>`;
    let column = 0;
    let cells = "";
    for (let count = 1 + this.#below(4); count > 0; count--) {
      cells += this.#cell(row, column);
      column += 1 + (this.#chance(0.2) ? 1 : 0);
    }
    return `<row${attributes}>${cells}</row>`;
  }

  #cell(row: number, column: number): string {
    const name = this.#chance(0.1) ? "x:c" : "c";
    const letter = COLUMN_LETTERS[column % COLUMN_LETTERS.length] ?? "A";
    const reference = this.#choose({
      read: [
        `${letter}${row}`,
        `${letter}${row}`,
        `${letter}${row}`,
        `$${letter}$${row}`,
        `${letter.toLowerCase()}${row}`,
        row < 10 ? `${letter}&#${48 + row};` : `${letter}${row}`,
      ],
      refused: [`${letter}${row + 1}`, `${letter}0`, `${letter}`],
    });
    const type = this.#pick(["", "", "n", "s", "str", "b", "e", "inlineStr", "z"]);
    const style = this.#choose({ read: ["1", "3", " 4 "], refused: ["x"] });
    const attributes = [
      this.#chance(0.85) ? ` r="${reference}"` : "",
      this.#chance(0.3) ? ` s="${style}"` : "",
      type === "" ? "" : ` ${this.#chance(0.1) ? "x:" : ""}t="${type}"`,
      this.#chance(0.1) ? ` cm="${this.#pick(["1", "0", "2", "x"])}"` : "",
      this.#chance(0.1) ? ` vm="${this.#pick(["1", "0", "x"])}"` : "",
    ].join("");
    const formula = this.#chance(0.25) ? this.#choose(FORMULAS) : "";
    const children = this.#chance(0.5)
      ? `${formula}${this.#value(type)}`
      : `${this.#value(type)}${formula}`;
    return children === "" && this.#chance(0.5)
      ? `<${name}${attributes}/>`
      : `<${name}${attributes}>${children}</${name}>`;
  }

  /** The value of a cell of `type`. A shared string index must be there; any other value may be left out. */
  #value(type: string): string {
    if (type === "inlineStr") return this.#pick(INLINE_STRINGS);
    const absent = this.#chance(0.15) && (type !== "s" || (this.#departs && this.#chance(0.3)));
    if (absent) return "";
    const values = TYPED_VALUES[type === "" ? "n" : type];
    if (values === undefined) throw new RangeError(`no values for ${type}`);
    return `<v>${this.#choose(values)}</v>`;
  }

  /** One of what the reader reads; in a worksheet with departures, now and then one it refuses. */
  #choose(choice: Choice): string {
    const refused = this.#departs && choice.refused.length > 0 && this.#chance(0.08);
    return this.#pick(refused ? choice.refused : choice.read);
  }

  #below(end: number): number {
    return Math.floor(this.#random() * end);
  }

  #chance(probability: number): boolean {
    return this.#random() < probability;
  }

  #pick<T>(items: readonly T[]): T {
    const item = items[this.#below(items.length)];
    if (item === undefined) throw new RangeError("nothing to pick");
    return item;
  }
}

/** The reader refused the worksheet: `reader-values.ts` throws a `TypeError` here. */
class Refused extends Error {}

/** The reader refused the worksheet for a sheet limit, which `assertResource` throws. */
class OverLimit extends Error {
  constructor(readonly resource: string) {
    super(resource);
  }
}

function hex(text: string): string {
  return Buffer.from(ENCODER.encode(text)).toString("hex") || "-";
}

/** The bits of a double, so both sides print a number the same way. */
function bits(value: number): string {
  return new BigUint64Array(new Float64Array([value]).buffer)[0]?.toString(16) ?? "";
}

function unsigned(value: string | undefined, description: string): number {
  try {
    return parseUnsigned(value, description);
  } catch {
    throw new Refused(description);
  }
}

/** The value `literalFromCell` reads, without the rules that need the workbook. */
function value_text(cell: SheetCell): string {
  const text = cell.value;
  switch (cell.t) {
    case "inlineStr":
      return `inline ${cell.inline === undefined ? "-" : hex(displayText(cell.inline))}`;
    case "s":
      return `shared ${unsigned(text, "shared string index")}`;
    case "str":
      return `text ${hex(decodeXstring(text))}`;
    case "b":
      return `boolean ${Number(text === "1" || text.toLowerCase() === "true")}`;
    case "d":
      if (isoDateSerial(text) === undefined) throw new Refused("date");
      return `date ${hex(text)}`;
    case "e":
      return `error ${hex(text)}`;
    default: {
      if (text === "") return "blank";
      const number = Number(text);
      if (!Number.isFinite(number)) throw new Refused("number");
      return `number ${bits(number)}`;
    }
  }
}

/** Whether an inline string holds rich text runs, and whether it holds a phonetic guide. */
function flattened(cell: SheetCell): string {
  const inline = cell.inline;
  if (cell.t !== "inlineStr" || inline === undefined) return "";
  const rich = xmlChild(inline, "r") !== undefined;
  const phonetic =
    xmlChild(inline, "rPh") !== undefined || xmlChild(inline, "phoneticPr") !== undefined;
  return ` rich=${Number(rich)} phonetic=${Number(phonetic)}`;
}

function cell_line(cell: SheetCell, row: number, column: number, row_style?: string): string {
  const style = unsigned(cell.s ?? row_style ?? "0", "style index");
  const formula = cell.formula;
  let formula_text = "";
  let saved: string;
  if (formula) {
    const type = formula.t ?? "normal";
    if (type === "shared" && !formula.si) throw new Refused("shared formula without an index");
    const area = type === "array" ? parseCellRect(formula.ref ?? "") : undefined;
    const kind = ["normal", "array", "shared", "dataTable"].includes(type) ? type : "unknown";
    formula_text =
      ` formula=${kind} si=${type === "shared" ? hex(formula.si ?? "") : "-"}` +
      ` area=${area ? `${area.r0},${area.c0},${area.r1},${area.c1}` : "-"}` +
      ` ref=${Number(formula.ref !== undefined)} source=${hex(decodeXstring(formula.text))}`;
    // The reader reads a formula cell's saved value only when the engine refuses the formula,
    // or for a data table, so a saved value it cannot read does not refuse the worksheet.
    try {
      saved = value_text(cell);
    } catch (error) {
      if (!(error instanceof Refused) || type === "dataTable") throw error;
      saved = "blank";
    }
  } else {
    saved = value_text(cell);
  }
  const records = `cm=${cell.cm === undefined ? "-" : hex(cell.cm)} vm=${cell.vm === undefined ? "-" : hex(cell.vm)}`;
  return `cell ${row},${column} style=${style} ${records} ${saved}${formula_text}${flattened(cell)}`;
}

/** The lines of one row, as `process_row` of `reader-rows.ts` reads it. */
function row_lines(sheet_row: SheetRow, inferred_row: number, context: Limits): string[] {
  const row = sheet_row.r === undefined ? inferred_row : unsigned(sheet_row.r, "row number") - 1;
  if (row < 0) throw new Refused("row number");
  if (row + 1 > context.maxRowsPerSheet) throw new OverLimit("maxRowsPerSheet");
  const height = Number(sheet_row.ht);
  const fixed = xmlBoolean(sheet_row.customHeight) && Number.isFinite(height) && height > 0;
  const outline = Number(sheet_row.outlineLevel ?? 0);
  if (!Number.isInteger(outline) || outline < 0 || outline > OUTLINE_LEVEL_MAX) {
    throw new Refused("outline level");
  }
  const row_style = xmlBoolean(sheet_row.customFormat) ? sheet_row.s : undefined;
  const lines = [
    `row ${row} height=${fixed ? bits(height) : "-"} hidden=${Number(xmlBoolean(sheet_row.hidden))}` +
      ` collapsed=${Number(xmlBoolean(sheet_row.collapsed))} outline=${outline}`,
  ];
  let inferred_column = 0;
  for (const cell of sheet_row.cells) {
    // A cell without `r` takes the next column; the reader spells that address and parses it.
    const address =
      cell.r === undefined ? { row, col: inferred_column } : parseCellReference(cell.r);
    if (!address || address.row !== row) throw new Refused("cell reference");
    inferred_column = address.col + 1;
    if (address.col + 1 > context.maxColumnsPerSheet) throw new OverLimit("maxColumnsPerSheet");
    lines.push(cell_line(cell, row, address.col, row_style));
  }
  return lines;
}

/** What the reader makes of `xml` under `limits`: its rows and cells, or why it refuses. */
function outcome(xml: string, limits: Partial<Limits>): string {
  const context = createCodecContext("import", { resourceLimits: limits });
  const lines: string[] = [];
  let inferred_row = 0;
  const stream: XmlChildStream = {
    parent: "sheetData",
    parentIsRoot: false,
    child: (element, root) => {
      if (xmlLocalName(element.name) !== "row") return;
      assertXmlRoot(root, "worksheet", MAIN_NAMESPACES, PART);
      const row = row_lines(sheetRowFromElement(element), inferred_row, context.limits);
      inferred_row = Number(row[0]?.split(" ")[1]) + 1;
      lines.push(...row);
    },
  };
  try {
    const root = parseXml(ENCODER.encode(xml), PART, context, stream);
    assertXmlRoot(root, "worksheet", MAIN_NAMESPACES, PART);
    const dimension = xmlChild(root, "dimension");
    const declared = dimension && xmlAttribute(dimension, "ref");
    if (declared) {
      const area = parseCellRect(declared);
      if (!area) throw new Refused("dimension");
      lines.unshift(`dimension ${area.r0},${area.c0},${area.r1},${area.c1}`);
    }
    return lines.join("\n");
  } catch (error) {
    // A limit error names its limit in `resource`; core's class is not imported here, because
    // this file and the reader would each load their own copy of it.
    if (error instanceof Refused || error instanceof TypeError) return "refused invalid";
    if (error instanceof Error && "resource" in error) return `refused limit ${error.resource}`;
    throw error;
  }
}

/** One length-prefixed block: `name bytes`, a line break, the text, a line break. */
function block(name: string, text: string): string {
  return `${name} ${ENCODER.encode(text).length}\n${text}\n`;
}

let fixture = "";
for (let seed = 1; seed <= WORKSHEETS + TYPED_WORKSHEETS; seed++) {
  const xml =
    seed <= WORKSHEETS ? new WorksheetText(seed).worksheet() : new TypedWorksheet(seed).worksheet();
  fixture += `case ${seed}\n${block("xml", xml)}`;
  let unlimited: string | undefined;
  for (const [name, limits] of LIMITS) {
    const read = outcome(xml, limits);
    unlimited ??= read;
    // A limit set that changes nothing is left out; the first set, the defaults, is always written.
    if (name === "default" || read !== unlimited) fixture += block(name, read);
  }
}
const target = new URL("./tree-oracle.txt", import.meta.url);
await Bun.write(target, fixture);
process.stdout.write(
  `${WORKSHEETS + TYPED_WORKSHEETS} worksheets, ${ENCODER.encode(fixture).length} bytes\n`,
);
