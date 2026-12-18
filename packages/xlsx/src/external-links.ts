import type { ExternalLink, ExternalLinkValue } from "@sheetwrite/core";
import { cellA1, MAX_EXTERNAL_SHEET_AREA } from "@sheetwrite/core/codec";
import {
  externalSheetText,
  formulaCallsExternalData,
  rewriteExternalSheets,
} from "@sheetwrite/core/external-links";

import { parseCellReference } from "./cell-reference.js";
import { MAIN_NS, RELATIONSHIPS_NS } from "./format.js";
import type { OpcPackage, OpcRelationship } from "./opc.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import {
  decodeXstring,
  encodeXstring,
  escapeXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
} from "./xml.js";

/*
 * External workbook links (ECMA-376 Part 1, §18.14). The workbook part lists
 * its links in `<externalReferences>`; file formulas name a link by its
 * position there (`[1]Annual!C10`), and Sheetwrite formulas by its file name
 * (`[Budget.xlsx]Annual!C10`). Each `externalLink` part holds the saved values
 * in `<sheetDataSet>`, and its relationship holds the linked file.
 */

export const EXTERNAL_LINK_REL = `${RELATIONSHIPS_NS}/externalLink`;
const EXTERNAL_LINK_PATH_REL = `${RELATIONSHIPS_NS}/externalLinkPath`;
export const EXTERNAL_LINK_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml";
/** Excel's error values, which link values and cached formula results can hold. */
export const ERROR_VALUES: Readonly<Record<string, true>> = {
  "#DIV/0!": true,
  "#NULL!": true,
  "#SPILL!": true,
  "#CALC!": true,
  "#VALUE!": true,
  "#REF!": true,
  "#NAME?": true,
  "#NUM!": true,
  "#N/A": true,
};
/** Most saved link cells one import keeps, which bounds engine memory. */
const MAX_LINK_CELLS = 1_000_000;
/**
 * Excel's Euro Currency Tools add-in. A file calls its EUROCONVERT through a
 * link to the add-in, `[1]!EUROCONVERT(...)`, which the engine computes
 * itself; Sheetwrite formulas call it as `EUROCONVERT(...)`.
 */
const EURO_TOOLS_BOOK = "EUROTOOL.XLAM";
const EURO_TOOLS_LIBRARY_REL =
  "http://schemas.microsoft.com/office/2006/relationships/xlExternalLinkPath/xlLibrary";
/** The add-in's function name where a formula calls it. */
const EURO_TOOLS_CALL = /(?<![\p{L}\p{N}_.!\]])EUROCONVERT(?=\s*\()/giu;
/** A link index before the add-in's function, as a file writes the call. */
const LINKED_EURO_TOOLS_CALL = /\[(\d+)\]!(?=EUROCONVERT\s*\()/giu;
/** Formula text in double or single quotes, which a rewrite leaves alone. */
const QUOTED_TEXT = /("(?:[^"]|"")*"|'(?:[^']|'')*')/u;

export interface ImportedExternalLinks {
  /** Links Sheetwrite reads, in `<externalReferences>` order. */
  readonly links: ExternalLink[];
  /** The book name of each `[n]` index of file formulas; undefined for a link it cannot read. */
  readonly books: readonly (string | undefined)[];
  /** The part of each read link, by book name. */
  readonly parts: ReadonlyMap<string, string>;
}

/** The file name in a link target such as `file:///C:\Reports\Budget.xlsx`. */
function book_name(target: string): string {
  const name = target.slice(Math.max(target.lastIndexOf("/"), target.lastIndexOf("\\")) + 1);
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
}

function link_value(cell: XmlElement): ExternalLinkValue | undefined {
  const text = xmlChild(cell, "v")?.text;
  if (text === undefined) return undefined;

  switch (xmlAttribute(cell, "t") ?? "n") {
    case "b":
      return text === "1";
    case "e":
      return Object.hasOwn(ERROR_VALUES, text) ? { error: text } : undefined;
    case "str":
    case "s":
    case "inlineStr":
      return decodeXstring(text);
    default: {
      const number = Number(text);
      return Number.isFinite(number) ? number : undefined;
    }
  }
}

/** The link in one `externalLink` part, or undefined when it is not a workbook link. */
function read_link(
  package_file: OpcPackage,
  part: string,
  budget: { cells: number },
  context: XlsxCodecContext,
): ExternalLink | undefined {
  const book = xmlChild(package_file.readXml(part), "externalBook");
  const relationship_id = book && xmlAttribute(book, "id");
  const target = package_file
    .relationships(part)
    .find((relationship) => relationship.id === relationship_id)?.target;
  if (!book || !target) return undefined;

  const sheets = xmlChildren(xmlChild(book, "sheetNames") ?? book, "sheetName").map((sheet) => ({
    name: decodeXstring(xmlAttribute(sheet, "val") ?? ""),
    cells: [] as ExternalLink["sheets"][number]["cells"],
  }));
  for (const data of xmlChildren(xmlChild(book, "sheetDataSet") ?? book, "sheetData")) {
    const sheet = sheets[Number(xmlAttribute(data, "sheetId"))];
    for (const row of sheet ? xmlChildren(data, "row") : []) {
      for (const cell of xmlChildren(row, "cell")) {
        const address = parseCellReference(xmlAttribute(cell, "r") ?? "");
        const value = link_value(cell);
        if (!address || value === undefined) continue;
        if (budget.cells >= MAX_LINK_CELLS) {
          emitWarning(context, {
            code: "unsupported-feature",
            message: `Saved values of external links past ${MAX_LINK_CELLS} cells were dropped`,
            part,
          });
          return undefined;
        }
        budget.cells += 1;
        sheet?.cells.push({ ...address, value });
      }
    }
  }

  for (const sheet of sheets) {
    let rows = 1;
    let columns = 1;
    for (const cell of sheet.cells) {
      rows = Math.max(rows, cell.row + 1);
      columns = Math.max(columns, cell.col + 1);
    }
    if (rows * columns <= MAX_EXTERNAL_SHEET_AREA) continue;
    emitWarning(context, {
      code: "unsupported-feature",
      message: `Saved values of linked sheet ${sheet.name} span more than ${MAX_EXTERNAL_SHEET_AREA} cells and were dropped`,
      part,
    });
    sheet.cells = [];
  }
  // A name's `sheetId` is the index of its sheet in `sheetNames`.
  const names = xmlChildren(xmlChild(book, "definedNames") ?? book, "definedName").flatMap(
    (defined_name) => {
      const name = decodeXstring(xmlAttribute(defined_name, "name") ?? "");
      const refers_to = decodeXstring(xmlAttribute(defined_name, "refersTo") ?? "");
      const sheet_id = xmlAttribute(defined_name, "sheetId");
      const sheet = sheet_id === undefined ? undefined : sheets[Number(sheet_id)]?.name;
      return name && refers_to
        ? [sheet ? { name, refersTo: refers_to, sheet } : { name, refersTo: refers_to }]
        : [];
    },
  );
  return {
    book: book_name(target),
    target,
    sheets: sheets.filter((sheet) => sheet.name),
    ...(names.length > 0 ? { names } : {}),
  };
}

/** Read the workbook links that file formulas name by `[n]`. */
export async function readExternalLinks(
  packageFile: OpcPackage,
  workbookRoot: XmlElement,
  workbookRelationships: readonly OpcRelationship[],
  context: XlsxCodecContext,
): Promise<ImportedExternalLinks> {
  const links: ExternalLink[] = [];
  const books: (string | undefined)[] = [];
  const parts = new Map<string, string>();
  const budget = { cells: 0 };
  const references = xmlChild(workbookRoot, "externalReferences");
  for (const reference of references ? xmlChildren(references, "externalReference") : []) {
    const relationship = workbookRelationships.find(
      (candidate) => candidate.id === xmlAttribute(reference, "id"),
    );
    let link: ExternalLink | undefined;
    if (relationship && !relationship.external) {
      await packageFile.load([relationship.target]);
      link = read_link(packageFile, relationship.target, budget, context);
      packageFile.release([relationship.target]);
    }

    // A link that is not a workbook (DDE or OLE), or a second link to the
    // same file name, is not read; the reader warns for its relationship.
    const known =
      link && links.some((other) => other.book.toLowerCase() === link.book.toLowerCase());
    if (!link || !relationship || known) {
      books.push(undefined);
      continue;
    }
    // The add-in's calls become plain EUROCONVERT calls, so the workbook
    // keeps no link to it; an export writes the link again for its calls.
    if (is_euro_tools(link.book)) {
      books.push(link.book);
      continue;
    }
    links.push(link);
    books.push(link.book);
    parts.set(link.book, relationship.target);
  }
  return { links, books, parts };
}

/**
 * An imported formula with each `[n]` link index replaced by the book name,
 * or undefined when it calls a live external-data function or names a link
 * that was not read. A defined name of a link, `[1]!Total`, becomes
 * `Budget.xlsx!Total`, as Excel shows it.
 */
export function linkedFormula(
  formula: string,
  books: readonly (string | undefined)[] = [],
): string | undefined {
  if (formulaCallsExternalData(formula)) return undefined;
  const unlinked = outside_quotes(formula, (text) =>
    text.replace(LINKED_EURO_TOOLS_CALL, (qualifier, index: string) =>
      is_euro_tools(books[Number(index) - 1]) ? "" : qualifier,
    ),
  );
  return rewriteExternalSheets(unlinked, ({ book, sheet }) => {
    const name = /^\d+$/.test(book) ? books[Number(book) - 1] : undefined;
    return name ? externalSheetText(name, sheet) : undefined;
  });
}

/** The links an export writes from the model, with the `[n]` indexes formulas use. */
export class ExternalLinkExport {
  /** Links written from the model; copies, so the snapshot is never changed. */
  readonly written: ExternalLink[] = [];
  /** The `[n]` index of each book, by lowercase book name. */
  readonly #indexes = new Map<string, number>();

  /** `kept` are the books whose original parts the export writes back, in their order. */
  constructor(links: readonly ExternalLink[], kept: readonly string[]) {
    for (const book of kept) this.#indexes.set(book.toLowerCase(), this.#indexes.size + 1);
    for (const link of links) {
      if (this.#indexes.has(link.book.toLowerCase())) continue;
      this.#indexes.set(link.book.toLowerCase(), this.#indexes.size + 1);
      this.written.push({ ...link, sheets: [...link.sheets] });
    }
  }

  /**
   * The formula with each book name replaced by its `[n]` index: `[1]Annual`
   * for a sheet, `[1]` for a defined name. A book with no link gets one
   * without saved values, so Excel can still find the file.
   */
  fileFormula(formula: string): string {
    const rewritten = rewriteExternalSheets(formula, ({ book, sheet }) => {
      const key = book.toLowerCase();
      let index = this.#indexes.get(key);
      if (index === undefined) {
        index = this.#indexes.size + 1;
        this.#indexes.set(key, index);
        this.written.push({ book, target: book, sheets: [] });
      }

      const link = this.written.find((candidate) => candidate.book.toLowerCase() === key);
      if (link && sheet && !link.sheets.some((known) => known.name === sheet)) {
        link.sheets.push({ name: sheet, cells: [] });
      }
      return sheet ? externalSheetText(String(index), sheet) : `[${index}]`;
    });
    return outside_quotes(rewritten ?? formula, (text) =>
      text.replace(EURO_TOOLS_CALL, (name) => `[${this.#euro_tools_index()}]!${name}`),
    );
  }

  /** The `[n]` index of the Euro Currency Tools link, which the first call adds. */
  #euro_tools_index(): number {
    const key = EURO_TOOLS_BOOK.toLowerCase();
    const known = this.#indexes.get(key);
    if (known !== undefined) return known;
    const index = this.#indexes.size + 1;
    this.#indexes.set(key, index);
    this.written.push({ book: EURO_TOOLS_BOOK, target: EURO_TOOLS_BOOK, sheets: [] });
    return index;
  }
}

function is_euro_tools(book: string | undefined): boolean {
  return book?.toUpperCase() === EURO_TOOLS_BOOK;
}

/** `formula` with `rewrite` applied to each run of text outside quotes. */
function outside_quotes(formula: string, rewrite: (text: string) => string): string {
  return formula
    .split(QUOTED_TEXT)
    .map((part, index) => (index % 2 === 0 ? rewrite(part) : part))
    .join("");
}

/** The `externalLink` part of one link, and its relationships part. */
export function externalLinkPartXml(link: ExternalLink): { part: string; relationships: string } {
  let sheet_data = "";
  link.sheets.forEach((sheet, sheet_id) => {
    const rows = new Map<number, typeof sheet.cells>();
    for (const cell of sheet.cells) rows.set(cell.row, [...(rows.get(cell.row) ?? []), cell]);
    if (rows.size === 0) return;

    sheet_data += `<sheetData sheetId="${sheet_id}">`;
    for (const row of [...rows.keys()].sort((left, right) => left - right)) {
      sheet_data += `<row r="${row + 1}">`;
      const cells = rows.get(row) ?? [];
      for (const { col, value } of cells.sort((left, right) => left.col - right.col)) {
        const reference = cellA1(row, col);
        if (typeof value === "number")
          sheet_data += `<cell r="${reference}"><v>${value}</v></cell>`;
        else if (typeof value === "boolean") {
          sheet_data += `<cell r="${reference}" t="b"><v>${value ? 1 : 0}</v></cell>`;
        } else if (typeof value === "string") {
          sheet_data += `<cell r="${reference}" t="str"><v>${escapeXml(encodeXstring(value))}</v></cell>`;
        } else {
          sheet_data += `<cell r="${reference}" t="e"><v>${escapeXml(value.error)}</v></cell>`;
        }
      }
      sheet_data += "</row>";
    }
    sheet_data += "</sheetData>";
  });

  const sheet_names = link.sheets
    .map((sheet) => `<sheetName val="${escapeXml(encodeXstring(sheet.name))}"/>`)
    .join("");
  const defined_names = (link.names ?? [])
    .map(({ name, refersTo: refers_to, sheet }) => {
      const sheet_id =
        sheet === undefined ? -1 : link.sheets.findIndex((candidate) => candidate.name === sheet);
      return (
        `<definedName name="${escapeXml(encodeXstring(name))}" refersTo="${escapeXml(encodeXstring(refers_to))}"` +
        (sheet_id >= 0 ? ` sheetId="${sheet_id}"/>` : "/>")
      );
    })
    .join("");
  return {
    part:
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
      `<externalLink xmlns="${MAIN_NS}" xmlns:r="${RELATIONSHIPS_NS}"><externalBook r:id="rId1">` +
      // The schema needs a sheetName in sheetNames, and Excel does not open
      // a file with an empty one, as a link to the add-in has.
      (sheet_names ? `<sheetNames>${sheet_names}</sheetNames>` : "") +
      (defined_names ? `<definedNames>${defined_names}</definedNames>` : "") +
      (sheet_data ? `<sheetDataSet>${sheet_data}</sheetDataSet>` : "") +
      `</externalBook></externalLink>`,
    relationships:
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
      `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">` +
      `<Relationship Id="rId1" Type="${is_euro_tools(link.book) ? EURO_TOOLS_LIBRARY_REL : EXTERNAL_LINK_PATH_REL}" Target="${escapeXml(link.target)}" TargetMode="External"/>` +
      `</Relationships>`,
  };
}
