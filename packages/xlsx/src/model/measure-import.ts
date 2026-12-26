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

import { readBackupFile } from "./backup-read.js";
import { DAX_FUNCTIONS } from "./dax-functions.js";
import { DAX_PIECES, daxTable } from "./dax-pieces.js";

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

interface ScriptMeasure {
  readonly measure: ExcelMeasure;
  /** Whether Excel made it for a pivot's summary. */
  readonly forPivot: boolean;
}

/** The measures that the `CREATE MEASURE` statements of one command text define. */
function command_measures(text: string): ScriptMeasure[] {
  const starts = [...text.matchAll(CREATE_MEASURE)].map((match) => ({
    index: match.index,
    end: match.index + match[0].length,
  }));
  return starts.flatMap((start, position) => {
    const statement = text.slice(start.end, starts[position + 1]?.index ?? text.length);
    const head = MEASURE_HEAD.exec(statement);
    if (head === null) return [];
    const table = head[2]?.replaceAll("''", "'") ?? head[3] ?? "";
    const name = (head[4] ?? "").replaceAll("]]", "]");
    // The statement ends at its last `;`; a `;` inside a string stays in the DAX.
    const body = statement.slice(head[0].length);
    const end = body.lastIndexOf(";");
    const expression = (end < 0 ? body : body.slice(0, end)).trim();
    return expression === ""
      ? []
      : [{ measure: { table, name, expression }, forPivot: head[1] !== undefined }];
  });
}

function script_measures(part: Uint8Array, maxBytes: number): ScriptMeasure[] | undefined {
  const script = readBackupFile(part, (path) => MDX_SCRIPT.test(path), maxBytes);
  if (script === undefined) return undefined;
  const xml = new TextDecoder("utf-8").decode(script);
  return [...xml.matchAll(/<Text>([^<]*)<\/Text>/gu)].flatMap((match) =>
    command_measures(unescape_text(match[1] ?? "")),
  );
}

/**
 * The measures of the data model in `part`, Excel's `item.data`, or undefined
 * when its MDX script cannot be read. `maxBytes` bounds the script's size.
 */
export function readExcelMeasures(part: Uint8Array, maxBytes: number): ExcelMeasure[] | undefined {
  return script_measures(part, maxBytes)?.flatMap(({ measure, forPivot: for_pivot }) =>
    for_pivot ? [] : [measure],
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
export function readExcelSummaries(part: Uint8Array, maxBytes: number): ExcelSummary[] {
  return (script_measures(part, maxBytes) ?? []).flatMap(({ measure, forPivot: for_pivot }) => {
    if (!for_pivot) return [];
    const [, summary, table, column] = SUMMARY.exec(measure.expression) ?? [];
    if (summary === undefined || table === undefined || column === undefined) return [];
    return [
      {
        name: measure.name,
        summary,
        table: table.replaceAll("''", "'"),
        column: column.replaceAll("]]", "]"),
      },
    ];
  });
}

/**
 * The Sheetwrite formula of a measure of Excel's model, `=` and its DAX with
 * each model table named by its worksheet table (`tables`, by lower-case
 * model table name), or why the measure language cannot evaluate it.
 */
export function measureFormula(
  measure: ExcelMeasure,
  tables: ReadonlyMap<string, string>,
): { readonly formula: string } | { readonly reason: string } {
  let formula = "=";
  for (const match of measure.expression.matchAll(DAX_PIECES)) {
    const [piece, quoted_table, name, opener] = match;
    // A name before `[` is a table; a bare name is a whole table when the model has it.
    const table_name =
      quoted_table?.replaceAll("''", "'") ??
      (name !== undefined &&
      (opener === "[" || (opener === undefined && tables.has(name.toLowerCase())))
        ? name
        : undefined);
    if (table_name !== undefined) {
      const sheet_table = tables.get(table_name.toLowerCase());
      if (sheet_table === undefined) {
        return { reason: `it names ${table_name}, which is not a worksheet table` };
      }
      formula += daxTable(sheet_table);
      continue;
    }
    if (name !== undefined && opener === "(" && DAX_FUNCTIONS[name.toUpperCase()] !== true) {
      return { reason: `it calls ${name}, which Sheetwrite's measures do not evaluate` };
    }
    formula += piece;
  }
  return { formula };
}
