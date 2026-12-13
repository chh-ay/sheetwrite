import { describe, expect, it } from "bun:test";

import type { XlsxResourceLimits } from "@sheetwrite/core";

import { displayText } from "../src/reader-values.js";
import { createCodecContext } from "../src/resources.js";
import { type SheetRow, SheetRowScanner, sheetRowFromElement } from "../src/sheet-rows.js";
import {
  parseXml,
  parseXmlChunks,
  type XmlChildStream,
  type XmlElement,
  xmlChild,
  xmlLocalName,
  type XmlScanBudget,
} from "../src/xml.js";

const ENCODER = new TextEncoder();
const PART = "xl/worksheets/sheet1.xml";
const WORKSHEETS = 1_500;
const MAX_ROWS = 4;
const MAX_CELLS = 4;
const MAX_CHUNK_BYTES = 48;

/** Limits the generated rows reach, so the scanner must leave them to the tree parser. */
const LIMITS: readonly Partial<XlsxResourceLimits>[] = [
  {},
  { maxXmlDepth: 4 },
  { maxXmlDepth: 5 },
  { maxXmlDepth: 6 },
  { maxXmlAttributesPerElement: 2 },
  { maxXmlTextBytes: 9 },
  { maxXmlElements: 14 },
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
 * Worksheet text in the shapes writers use. Half the worksheets also hold, now and then, each
 * kind of departure the scanner must leave to the tree parser: prefixes, other spacing,
 * character references, comments, CDATA, rich text, unknown children, duplicate or broken
 * attributes, mismatched or missing end tags, and an early end.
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

/** What the reader reads of an inline string's element. */
function inline_view(inline: XmlElement | undefined) {
  return {
    text: inline ? displayText(inline) : "",
    rich: inline !== undefined && xmlChild(inline, "r") !== undefined,
    phonetic:
      inline !== undefined &&
      (xmlChild(inline, "rPh") !== undefined || xmlChild(inline, "phoneticPr") !== undefined),
  };
}

function row_view(row: SheetRow) {
  return {
    ...row,
    cells: row.cells.map((cell) => ({ ...cell, inline: inline_view(cell.inline) })),
  };
}

async function* chunks(bytes: Uint8Array, random: () => number): AsyncGenerator<Uint8Array> {
  for (let start = 0; start < bytes.length;) {
    const end = start + 1 + Math.floor(random() * MAX_CHUNK_BYTES);
    yield bytes.subarray(start, end);
    start = end;
  }
}

interface Outcome {
  readonly rows: unknown[];
  readonly error?: string;
}

/** The rows a parser hands on, and the error it ends with; counts the rows the scanner read. */
async function read(
  xml: string,
  limits: Partial<XlsxResourceLimits>,
  parser: "buffered" | "chunked",
  scanned: { rows: number } | undefined,
  seed: number,
): Promise<Outcome> {
  const context = createCodecContext("import", { resourceLimits: limits });
  const scanner = new SheetRowScanner(context.limits);
  const rows: unknown[] = [];
  const stream: XmlChildStream = {
    parent: "sheetData",
    parentIsRoot: false,
    child: (element) => {
      if (xmlLocalName(element.name) === "row") rows.push(row_view(sheetRowFromElement(element)));
    },
    ...(scanned && {
      scan: (source: string, start: number, budget: XmlScanBudget) => {
        const row = scanner.scan(source, start, budget);
        if (row) {
          scanned.rows += 1;
          rows.push(row_view(row.row));
        }
        return row;
      },
    }),
  };
  const bytes = ENCODER.encode(xml);
  try {
    if (parser === "buffered") parseXml(bytes, PART, context, stream);
    else await parseXmlChunks(chunks(bytes, random_source(seed)), PART, context, stream);
    return { rows };
  } catch (error) {
    if (!(error instanceof Error)) throw error;
    return { rows, error: `${error.name}: ${error.message}` };
  }
}

describe("sheetData row scanner", () => {
  it("reads the rows, errors and limits the tree parser reads, in both parsers", async () => {
    const scanned = { rows: 0 };
    let tree_rows = 0;
    for (let seed = 1; seed <= WORKSHEETS; seed++) {
      const xml = new WorksheetText(seed).worksheet();
      for (const limits of LIMITS) {
        for (const parser of ["buffered", "chunked"] as const) {
          const tree = await read(xml, limits, parser, undefined, seed);
          const scan = await read(xml, limits, parser, scanned, seed);
          tree_rows += tree.rows.length;
          if (JSON.stringify(scan) !== JSON.stringify(tree)) {
            expect({ seed, limits, parser, xml, outcome: scan }).toEqual({
              seed,
              limits,
              parser,
              xml,
              outcome: tree,
            });
          }
        }
      }
    }
    // Both paths ran: the scanner read most rows and left the rest to the tree parser.
    expect(scanned.rows).toBeGreaterThan(tree_rows / 3);
    expect(scanned.rows).toBeLessThan(tree_rows);
  });
});
