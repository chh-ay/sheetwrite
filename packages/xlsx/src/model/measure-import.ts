/*
 * The measures of an Excel data model, read from `xl/model/item.data`.
 *
 * Excel keeps each measure as a command of the cube's MDX script
 * (`MdxScript.<n>.scr.xml`, an Analysis Services `MdxScript` object:
 * [MS-XLDM] 2.2.2 and the ASSL `Command` element), whose text is
 * `CREATE MEASURE 'Table'[Name]=<DAX>;`. A measure Excel made for a pivot's
 * summary of a column is `CREATE MEASURE [Model].'Table'[Sum of Amount]=…`;
 * it belongs to that pivot, so import leaves it out, and a pivot over the kept model names it.
 */

import type { OpenExcelModel } from "@sheetwrite/core/codec";

/** A measure of Excel's data model, by Excel's names. */
export interface ExcelMeasure {
  /** The model table the measure belongs to. */
  readonly table: string;
  readonly name: string;
  /** Its DAX text, as Excel wrote it. */
  readonly expression: string;
}

const MDX_SCRIPT = /\\MdxScript\.\d+\.scr\.xml$/iu;
const CREATE_MEASURE = /^[ \t]*CREATE[ \t]+MEASURE[ \t]+/gimu;
const MEASURE_HEAD =
  /^(\[Model\]\.)?(?:'((?:[^']|'')+)'|([^\s'[\]]+))\[((?:[^\]]|\]\])+)\]\s*=\s*/u;

function unescape_text(value: string): string {
  return value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replace(/&#(\d+);/gu, (_, code: string) => String.fromCodePoint(Number(code)))
    .replace(/&#x([\da-f]+);/giu, (_, code: string) =>
      String.fromCodePoint(Number.parseInt(code, 16)),
    )
    .replaceAll("&amp;", "&");
}

/** The measures of one command text: those that Excel made for a pivot (`implicit`), or the others. */
function command_measures(text: string, implicit: boolean): ExcelMeasure[] {
  const starts = [...text.matchAll(CREATE_MEASURE)].map((match) => ({
    index: match.index,
    end: match.index + match[0].length,
  }));
  return starts.flatMap((start, position) => {
    const statement = text.slice(start.end, starts[position + 1]?.index ?? text.length);
    const head = MEASURE_HEAD.exec(statement);
    if (head === null || (head[1] !== undefined) !== implicit) return [];
    const table = head[2]?.replaceAll("''", "'") ?? head[3] ?? "";
    const name = (head[4] ?? "").replaceAll("]]", "]");
    // The statement ends at its last `;`; a `;` inside a string stays in the DAX.
    const body = statement.slice(head[0].length);
    const end = body.lastIndexOf(";");
    const expression = (end < 0 ? body : body.slice(0, end)).trim();
    return expression === "" ? [] : [{ table, name, expression }];
  });
}

/**
 * The measures of the data model in `part`, or undefined when it has no MDX script. `implicit`
 * gives the measures that Excel made for pivots instead.
 */
export function readExcelMeasures(
  part: Pick<OpenExcelModel, "files">,
  implicit = false,
): ExcelMeasure[] | undefined {
  const [script] = part.files((path) => MDX_SCRIPT.test(path));
  if (script === undefined) return undefined;
  const xml = new TextDecoder("utf-8").decode(script.content);
  return [...xml.matchAll(/<Text>([^<]*)<\/Text>/gu)].flatMap((match) =>
    command_measures(unescape_text(match[1] ?? ""), implicit),
  );
}

/** A measure that Excel made for a pivot's summary of a column, such as `SUM('Orders'[Amount])`. */
export interface ExcelSummary {
  readonly name: string;
  readonly summary: string;
  readonly table: string;
  readonly column: string;
}

const SUMMARY = /^(\w+)\('((?:[^']|'')+)'\[((?:[^\]]|\]\])+)\]\)$/u;

/** The summaries that Excel's data model in `part` has for its pivots. */
export function readExcelSummaries(part: Pick<OpenExcelModel, "files">): ExcelSummary[] {
  return (readExcelMeasures(part, true) ?? []).flatMap(({ name, expression }) => {
    const [, summary, table, column] = SUMMARY.exec(expression) ?? [];
    if (summary === undefined || table === undefined || column === undefined) return [];
    return [
      { name, summary, table: table.replaceAll("''", "'"), column: column.replaceAll("]]", "]") },
    ];
  });
}
