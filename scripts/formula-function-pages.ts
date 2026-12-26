/**
 * One reference page per formula function, under its family page
 * (`/docs/reference/formula-functions/lookup-reference/xlookup/`): what it
 * does, its syntax and arguments, an example with its result, how it differs
 * from Excel, the checks recorded in Excel with their evidence, the engine
 * family it loads from, and related functions. Everything comes from the
 * formula contract inventory, the reference text, the compatibility test set
 * and the engine source, so a page cannot drift from what the engine runs.
 */
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";

import { repositorySourceUrl } from "../docs/src/lib/repository.js";
import { compareReviewedObservation } from "./conformance/compare.js";
import type {
  ConformanceCase,
  ConformanceCorpus,
  ConformanceResult,
  ReviewedObservation,
} from "./conformance/types.js";

/** One argument as the page lists it, under Excel's name for it. */
interface FunctionPageArgument {
  readonly name: string;
  /** What it means; a pair's two texts one after the other. */
  readonly description: string;
  readonly required: boolean;
  readonly accepts: readonly string[];
  readonly repeat: string;
  readonly refusesValues: true | "first" | undefined;
}

/** What `renderFunctionPage` needs to know about one function. */
export interface FunctionPageInput {
  readonly name: string;
  readonly aliases: readonly string[];
  readonly summary: string;
  /** Whether another function has the same summary, as a compatibility twin does. */
  readonly summaryShared: boolean;
  /** The call syntax as static HTML, as the family table shows it. */
  readonly syntaxHtml: string;
  readonly arguments: readonly FunctionPageArgument[];
  readonly returns: string;
  readonly family: { readonly title: string; readonly href: string };
  /** Where this function differs from Excel; empty when it does not. */
  readonly excelDifferences: readonly string[];
  readonly volatile: boolean;
  /** The engine family that holds it, or undefined for the primary module. */
  readonly engineFamily: string | undefined;
  readonly checks: readonly ConformanceCase[];
  readonly related: ReadonlyArray<{ readonly name: string; readonly href: string }>;
}

const SEARCH_DESCRIPTION_MAX = 160;
const EXCEL_PRODUCERS = new Set(["excel-desktop", "excel-web"]);
const CAPTURES_DIRECTORY = "scripts/conformance/captures";

/**
 * A function's page slug: `NETWORKDAYS.INTL` → `networkdays-intl`. `INDEX`
 * becomes `index-function`, because an `index.md` would be its family's own page.
 */
export function functionSlug(name: string): string {
  const slug = name
    .toLowerCase()
    .replaceAll(/[^a-z0-9]+/gu, "-")
    .replaceAll(/(^-|-$)/gu, "");
  return slug === "index" ? "index-function" : slug;
}

/** A Markdown table cell. */
function cell(text: string): string {
  return text.replaceAll("|", "\\|").replaceAll("\n", " ").trim();
}

/** Inline code that may hold backticks. */
function code(text: string): string {
  const fence = text.includes("`") ? "``" : "`";
  return `${fence}${text.includes("`") ? ` ${text} ` : text}${fence}`;
}

function result_text(result: ConformanceResult): string {
  switch (result.type) {
    case "boolean":
      return result.value ? "TRUE" : "FALSE";
    case "number":
      return String(result.value);
    case "string":
      return JSON.stringify(result.value);
    case "error":
      return result.error;
    case "blank":
      return "(blank)";
    case "array":
      return `${result.rows} × ${result.columns} array`;
    case "workbook":
      return "workbook";
    case "unsupported":
      return "not run";
  }
}

const ACCEPTS_WORDS: Readonly<Record<string, string>> = {
  scalar: "a value",
  reference: "a reference",
  range: "a range",
  array: "an array",
  name: "a name",
};

const RETURNS_WORDS: Readonly<Record<string, string>> = {
  scalar: "one value",
  array: "an array, which spills into the cells beside it",
  reference: "a reference, which other functions can take as a range",
  contextual: "one value or an array, depending on its arguments",
};

const REPEAT_WORDS: Readonly<Record<string, string>> = {
  once: "",
  "one-or-more": " Repeats: one or more.",
  "zero-or-more": " Repeats: zero or more.",
  paired: " Repeats in pairs.",
};

/** Plain text as Markdown, so `*` and `[0-9]` stay as they are. */
function plain(text: string): string {
  return text.replaceAll(/[*[\]<]/gu, String.raw`\$&`);
}

function argument_row(argument: FunctionPageArgument): string {
  const kinds = argument.accepts.map((kind) => ACCEPTS_WORDS[kind] ?? kind);
  const listed =
    kinds.length < 2 ? (kinds[0] ?? "") : `${kinds.slice(0, -1).join(", ")} or ${kinds.at(-1)}`;
  const refuses =
    argument.refusesValues === undefined
      ? ""
      : argument.refusesValues === "first"
        ? " The first of each pair must be a reference."
        : " It must be a reference; a typed value is refused.";
  return `| ${code(argument.name)} | ${argument.required ? "Yes" : "No"} | ${cell(`${plain(argument.description)} Takes ${listed}.${REPEAT_WORDS[argument.repeat] ?? ""}${refuses}`)} |`;
}

/** A cell reference or range in a formula: `A1`, `$B$2`, `A1:A3`. */
const REFERENCE = /\$?([A-Z]{1,3})\$?(\d+)(?::\$?([A-Z]{1,3})\$?(\d+))?/gu;

function column_number(letters: string): number {
  let column = 0;
  for (const letter of letters) column = column * 26 + letter.charCodeAt(0) - 64;
  return column;
}

/** Whether `formula` reads `cell`, directly or inside a range. */
function reads_cell(formula: string, cell: string): boolean {
  const [, letters = "", row = ""] = /^([A-Z]{1,3})(\d+)$/u.exec(cell) ?? [];
  const column = column_number(letters);
  const row_number = Number(row);
  for (const [, from_column = "", from_row = "", to_column, to_row] of formula.matchAll(
    REFERENCE,
  )) {
    const left = column_number(from_column);
    const top = Number(from_row);
    const right = to_column === undefined ? left : column_number(to_column);
    const bottom = to_row === undefined ? top : Number(to_row);
    if (
      column >= Math.min(left, right) &&
      column <= Math.max(left, right) &&
      row_number >= Math.min(top, bottom) &&
      row_number <= Math.max(top, bottom)
    ) {
      return true;
    }
  }
  return false;
}

/** The cells of a check that `formula` reads, as `A1 = -100, A2 = 60`. */
function inputs_text(check: ConformanceCase, formula: string): string {
  return (check.inputs ?? [])
    .filter((input) => reads_cell(formula, input.cell))
    .map(
      (input) =>
        `${input.cell} = ${typeof input.value === "string" ? JSON.stringify(input.value) : String(input.value)}`,
    )
    .join(", ");
}

/** The index just past the parenthesis that closes the call opening at `start`, quotes respected. */
function call_end(formula: string, start: number): number | undefined {
  let depth = 0;
  let quoted = false;
  for (let index = start; index < formula.length; index++) {
    const char = formula[index];
    if (char === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (char === "(") depth++;
    else if (char === ")" && --depth === 0) return index + 1;
  }
  return undefined;
}

const LITERAL = /^(?:-?\d+(?:\.\d+)?(?:E[+-]?\d+)?|"[^"]*"|TRUE|FALSE|#[A-Z0-9/!?]+)$/iu;
/** What follows the call in a tolerance check, `-(0.9087888))<5E-8`: the expected number. */
const WITHIN_TOLERANCE = /^-\(?(-?\d+(?:\.\d+)?(?:E[+-]?\d+)?)\)?\)<\d+(?:\.\d+)?(?:E[+-]?\d+)?$/iu;

const EXAMPLE_VERBS: Readonly<Record<Example["kind"], string>> = {
  exact: "returns",
  approximate: "returns about",
  array: "spills the array",
  check: "is",
};

/** What follows the call in an array check, `={"1","2";"3","4"})`: the expected array. */
const ARRAY_RESULT = /^=(\{[^{}]*\})\)$/u;

interface Example {
  readonly check: ConformanceCase;
  readonly formula: string;
  readonly result: string;
  /** How the result reads: exactly, within the check's tolerance, as the array the formula spills, or as a whole check's value. */
  readonly kind: "exact" | "approximate" | "array" | "check";
}

/**
 * A check read as an example of the function alone: `=XLOOKUP(60,A1:A3,B1:B3)=2`
 * is `=XLOOKUP(60,A1:A3,B1:B3)` returning `2`, and
 * `=ABS(NORM.DIST(42,40,1.5,TRUE)-0.9087888)<5E-8` is `=NORM.DIST(42,40,1.5,TRUE)`
 * returning about `0.9087888`. Undefined for a check of another shape.
 */
function example_of(name: string, check: ConformanceCase): Example | undefined {
  const formula = check.formula ?? "";
  if (check.expected.type !== "boolean" || !check.expected.value) return undefined;
  const call = `${name}(`;
  if (formula.startsWith(`=${call}`)) {
    const end = call_end(formula, 1);
    const rest = end === undefined ? "" : formula.slice(end);
    if (end !== undefined && rest.startsWith("=") && LITERAL.test(rest.slice(1))) {
      return { check, formula: formula.slice(0, end), result: rest.slice(1), kind: "exact" };
    }
  }
  if (formula.startsWith(`=ABS(${call}`)) {
    const start = "=ABS(".length;
    const end = call_end(formula, start);
    const expected = end === undefined ? undefined : WITHIN_TOLERANCE.exec(formula.slice(end))?.[1];
    if (end !== undefined && expected !== undefined) {
      return {
        check,
        formula: `=${formula.slice(start, end)}`,
        result: expected,
        kind: "approximate",
      };
    }
  }
  if (formula.startsWith(`=AND(${call}`)) {
    const start = "=AND(".length;
    const end = call_end(formula, start);
    const expected = end === undefined ? undefined : ARRAY_RESULT.exec(formula.slice(end))?.[1];
    if (end !== undefined && expected !== undefined) {
      return { check, formula: `=${formula.slice(start, end)}`, result: expected, kind: "array" };
    }
  }
  return undefined;
}

/** The page's example: the first check that reads as the function alone, or else the first check whole, with its result. */
function page_example(name: string, checks: readonly ConformanceCase[]): Example | undefined {
  for (const check of checks) {
    const example = example_of(name, check);
    if (example !== undefined) return example;
  }
  const [first] = checks;
  return first === undefined
    ? undefined
    : {
        check: first,
        formula: first.formula ?? "",
        result: result_text(first.expected),
        kind: "check",
      };
}

function excel_observations(check: ConformanceCase): ReviewedObservation[] {
  return check.observations.filter(
    (observation): observation is ReviewedObservation =>
      observation.status === "reviewed" && EXCEL_PRODUCERS.has(observation.producer),
  );
}

/** Links to the capture files Excel's results were read from, numbered when there are several. */
function capture_links(checks: readonly ConformanceCase[]): string {
  const captures = [
    ...new Set(
      checks.flatMap((check) =>
        excel_observations(check).flatMap((observation) =>
          observation.artifactSha256 === undefined ? [] : [observation.artifactSha256],
        ),
      ),
    ),
  ];
  return captures
    .map(
      (sha, index) =>
        `[capture${captures.length > 1 ? ` ${index + 1}` : ""}](${repositorySourceUrl(`${CAPTURES_DIRECTORY}/${sha}.json`)})`,
    )
    .join(", ");
}

/**
 * The page's description: its summary's first sentence and what the page
 * holds, within a search result. A summary that another function shares, as a
 * compatibility twin does, starts with the function's name to keep it unique.
 */
function description_of(input: FunctionPageInput, first: string, recorded: number): string {
  const lead = input.summaryShared ? `${input.name}: ${first}` : first;
  const tails = [
    ` Syntax, arguments, an example and ${recorded} checks recorded in Excel.`,
    " Syntax, an example and its Excel checks.",
    "",
  ];
  const fits = tails.find((tail) => lead.length + tail.length <= SEARCH_DESCRIPTION_MAX) ?? "";
  return `${lead}${recorded > 0 ? fits : ""}`;
}

/** One function's reference page, as Markdown. */
export function renderFunctionPage(input: FunctionPageInput): string {
  const { name } = input;
  const recorded = input.checks.filter((check) => excel_observations(check).length > 0);
  const differing = recorded.filter((check) =>
    excel_observations(check).some(
      (observation) =>
        compareReviewedObservation(check.expected, observation, check.knownDivergence).length > 0,
    ),
  );
  const versions = [
    ...new Set(
      recorded.flatMap((check) => excel_observations(check).map((o) => o.producerVersion)),
    ),
  ].sort();
  const [first = input.summary, ...rest] = input.summary.split(/(?<=\.)\s/u);
  const lines = [
    "---",
    `title: ${JSON.stringify(name)}`,
    `headTitle: ${JSON.stringify(`${name} function`)}`,
    `description: ${JSON.stringify(description_of(input, first, recorded.length))}`,
    "---",
    "",
  ];
  // The page shows its description under the title, so the body goes on from there.
  const intro = [
    ...rest,
    ...(input.aliases.length > 0 ? [`Also written as ${input.aliases.map(code).join(", ")}.`] : []),
  ].join(" ");
  if (intro !== "") lines.push(intro, "");
  lines.push(
    "## Syntax",
    "",
    // The open tag alone on its line starts an HTML block.
    "<p>",
    input.syntaxHtml,
    "</p>",
    "",
  );
  if (input.arguments.length > 0) {
    lines.push(
      "| Argument | Required | Meaning |",
      "| --- | --- | --- |",
      ...input.arguments.map(argument_row),
      "",
    );
  }
  lines.push(`${name} returns ${RETURNS_WORDS[input.returns] ?? input.returns}.`, "");

  const example = page_example(name, input.checks);
  if (example !== undefined) {
    const inputs = inputs_text(example.check, example.formula);
    lines.push(
      "## Example",
      "",
      `${inputs === "" ? "" : `With ${inputs}, `}${code(example.formula)} ${EXAMPLE_VERBS[example.kind]} ${code(example.result)}.`,
      "",
    );
  }

  lines.push("## Compared with Excel", "");
  if (input.excelDifferences.length > 0) {
    lines.push(
      `Where ${name} gives a different result from Excel:`,
      "",
      ...input.excelDifferences.map((note) => `- ${note}`),
      "",
    );
  } else {
    lines.push(`${name} follows Excel's documented behaviour; no difference is known.`, "");
  }
  if (input.volatile) {
    lines.push(
      `${name} is volatile, as in Excel: it recalculates after every edit, not only when its arguments change.`,
      "",
    );
  }
  if (recorded.length > 0) {
    const agreement =
      differing.length === 0
        ? "Sheetwrite gives the same result in every one."
        : `Sheetwrite differs in ${differing.length} of them.`;
    const captures = capture_links(recorded);
    lines.push(
      `${recorded.length} checks of ${name} were recorded in ${versions.join(" and ")}. ${agreement} Each check is a formula over the cells it lists.${captures === "" ? "" : ` Excel's results were read from ${captures}.`} [Detailed compatibility results](/docs/reference/compatibility-results/) explains how the checks are made.`,
      "",
      "| Check | Cells | Excel | Sheetwrite |",
      "| --- | --- | --- | --- |",
      ...recorded.map((check) => {
        const [observation] = excel_observations(check);
        const excel = observation === undefined ? "—" : result_text(observation.result);
        const formula = check.formula ?? "";
        return `| ${code(formula)} | ${cell(inputs_text(check, formula)) || "—"} | ${code(excel)} | ${code(result_text(check.expected))} |`;
      }),
      "",
    );
  }

  lines.push(
    "## Engine family",
    "",
    input.engineFamily === undefined
      ? `${name} is in the engine's primary module, which loads with the engine.`
      : `${name} is in the engine's ${code(input.engineFamily)} family. The family loads the first time a formula calls one of its functions; until it arrives, the cell shows ${code("#GETTING_DATA")}. To load it up front, call ${code(`loadEngineFamilies(["${input.engineFamily}"])`)}.`,
    "See [Engine families](/docs/start/engine-families/).",
    "",
  );

  if (input.related.length > 0) {
    lines.push(
      "## Related functions",
      "",
      `More [${input.family.title.toLowerCase()} functions](${input.family.href}): ${input.related.map((entry) => `[${entry.name}](${entry.href})`).join(", ")}.`,
      "",
    );
  }
  return `${lines.join("\n").trimEnd()}\n`;
}

/** A `family_functions!` entry: `DATEDIF,` or `NETWORKDAYS_INTL = "NETWORKDAYS.INTL",`. */
const FAMILY_FUNCTION = /^\s*([A-Z][A-Z0-9_]*)\s*(?:=\s*"([^"]+)")?\s*,/gmu;
const FAMILY_FUNCTIONS_CALL = /family_functions!\s*\{([\s\S]*?)\n\}/gu;
const ANALYSIS_DIRECTORY = "crates/engine/src/eval/analysis";
/** A function of the engine's own table: `WeekNum => "WEEKNUM", …`. */
const TABLE_FUNCTION = /^\s+(\w+) => "([^"]+)",/gmu;
/** An arm of `module_of`: `Func::Pv | Func::Fv => Some(Module::Finance)`, in braces or not. */
const MODULE_ARM = /((?:Func::\w+\s*\|?\s*)+)=>\s*\{?\s*Some\(Module::(\w+)\)/gu;

/** The engine family of each function outside `eval/analysis`, from the list the engine asks by. */
async function families_of_table_functions(
  repository_root: string,
): Promise<ReadonlyMap<string, string>> {
  const engine = join(repository_root, "crates/engine/src");
  const [table, evaluation] = await Promise.all([
    readFile(join(engine, "calc/functions.rs"), "utf8"),
    readFile(join(engine, "eval/functions.rs"), "utf8"),
  ]);
  const names = new Map(
    [...table.matchAll(TABLE_FUNCTION)].map(([, variant, name]) => [variant, name]),
  );

  const families = new Map<string, string>();
  for (const [, functions = "", module = ""] of evaluation.matchAll(MODULE_ARM)) {
    for (const [, variant] of functions.matchAll(/Func::(\w+)/gu)) {
      const name = names.get(variant);
      if (name === undefined) throw new Error(`calc/functions.rs has no name for ${variant}`);
      families.set(name, module.toLowerCase());
    }
  }

  if (families.size === 0) throw new Error("eval/functions.rs lists no function by its module");
  return families;
}

/**
 * The engine family of every function a family module holds, by Excel name.
 * Each module under `eval/analysis` names its functions in `family_functions!`,
 * and `packages/wasm/families.json` puts the module in a family by its path;
 * `module_of` in `eval/functions.rs` names the others. A function in neither is
 * in the primary module.
 */
export async function engineFamiliesByFunction(
  repositoryRoot: string,
): Promise<ReadonlyMap<string, string>> {
  const rules: unknown = JSON.parse(
    await readFile(join(repositoryRoot, "packages/wasm/families.json"), "utf8"),
  );
  if (typeof rules !== "object" || rules === null)
    throw new Error("families.json is not an object");
  const family_of_module = new Map<string, string>();
  for (const [family, rule] of Object.entries(rules)) {
    const paths: unknown =
      typeof rule === "object" && rule !== null && "paths" in rule ? rule.paths : undefined;
    if (!Array.isArray(paths)) throw new Error(`families.json ${family} has no paths`);
    for (const path of paths) if (typeof path === "string") family_of_module.set(path, family);
  }

  const directory = join(repositoryRoot, ANALYSIS_DIRECTORY);
  const families = new Map(await families_of_table_functions(repositoryRoot));
  for (const file of (await readdir(directory)).filter((entry) => entry.endsWith(".rs")).sort()) {
    const family = family_of_module.get(`calculate::analysis::${file.replace(/\.rs$/u, "")}::`);
    if (family === undefined) continue;
    const source = await readFile(join(directory, file), "utf8");
    for (const [, body = ""] of source.matchAll(FAMILY_FUNCTIONS_CALL)) {
      for (const [, identifier = "", spelled] of body.matchAll(FAMILY_FUNCTION)) {
        const excel_name = spelled ?? identifier;
        if (!families.has(excel_name)) families.set(excel_name, family);
      }
    }
  }
  return families;
}

/** The checks of each function in the compatibility test set, by function name, in test-set order. */
export function checksByFunction(
  corpus: ConformanceCorpus,
): ReadonlyMap<string, ConformanceCase[]> {
  const checks = new Map<string, ConformanceCase[]>();
  for (const check of corpus.cases) {
    if (check.subject?.kind !== "function") continue;
    const list = checks.get(check.subject.name) ?? [];
    list.push(check);
    checks.set(check.subject.name, list);
  }
  return checks;
}
