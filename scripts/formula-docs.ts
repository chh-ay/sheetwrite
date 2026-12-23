import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

import { inlineIcon } from "../docs/src/icons/inline-icon.js";
import {
  FORMULA_FAMILY_CARDS,
  UNSUPPORTED_FORMULA_GROUPS,
} from "../docs/src/lib/formula-overview.js";
import { SHORT_CODE_CLASS, SHORT_CODE_LENGTH } from "../docs/src/lib/inline-code.js";
import type { ConformanceCase, ExcelAgreementCounts } from "./conformance/types.js";
import { html } from "./evidence-format.js";
import { validateFormulaContractRepository } from "./formula-contract.js";
import { functionSlug, renderFunctionPage } from "./formula-function-pages.js";

const DEFAULT_INVENTORY_PATH = "test/conformance/formula-contract.inventory.json";
const REQUIRED_SUPPORTED_COUNT = 100;

type JsonObject = Record<string, unknown>;

interface FormulaArgument {
  readonly name: string;
  readonly required: boolean;
  readonly default: unknown;
  readonly accepts: readonly string[];
  readonly repeat: string;
  /** Excel refuses a value here, not a reference; `"first"` for the first of each pair. */
  readonly refusesValues: true | "first" | undefined;
}

interface SignatureProfile {
  readonly arguments: readonly FormulaArgument[];
  readonly returns: string;
  /** `false` for an add-in function, which Excel enters with any arguments. */
  readonly entryChecked: boolean;
}

interface FormulaRecord {
  readonly canonical: string;
  readonly aliases: readonly string[];
  readonly family: string;
  readonly contractStatus: "required-supported" | "supported";
  readonly signature: string;
  readonly semantics: string;
  readonly dialects: string;
  readonly implementation: string;
  readonly version: number;
}

function object(value: unknown, label: string): JsonObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${label} must be an object`);
  }
  return value as JsonObject;
}

function string(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0) throw new Error(`${label} must be a string`);
  return value;
}

function string_array(value: unknown, label: string): string[] {
  if (!Array.isArray(value) || value.some((entry) => typeof entry !== "string")) {
    throw new Error(`${label} must be a string array`);
  }
  return value as string[];
}

function record_map(value: unknown, label: string): Record<string, JsonObject> {
  const source = object(value, label);
  return Object.fromEntries(
    Object.entries(source).map(([key, entry]) => [key, object(entry, `${label}.${key}`)]),
  );
}

function cell(value: string): string {
  return value.replaceAll("|", "\\|").replaceAll("\n", " ").trim();
}

/** A note as HTML, with its Markdown links to other docs pages as links. */
function note_html(note: string): string {
  return html(note).replaceAll(/\[([^\]]+)\]\((\/docs\/[^)\s]+)\)/gu, '<a href="$2">$1</a>');
}

function anchor(value: string): string {
  return value
    .toLowerCase()
    .replaceAll(/[^a-z0-9]+/gu, "-")
    .replaceAll(/(^-|-$)/gu, "");
}

function parse_signature_profiles(value: unknown): Record<string, SignatureProfile> {
  return Object.fromEntries(
    Object.entries(record_map(value, "signatureProfiles")).map(([id, raw]) => {
      const arguments_value = raw.arguments;
      if (!Array.isArray(arguments_value))
        throw new Error(`signatureProfiles.${id}.arguments must be an array`);
      const args = arguments_value.map((entry, index): FormulaArgument => {
        const argument = object(entry, `signatureProfiles.${id}.arguments[${index}]`);
        if (typeof argument.required !== "boolean") {
          throw new Error(`signatureProfiles.${id}.arguments[${index}].required must be boolean`);
        }
        const refuses_values = argument.refusesValues;
        if (refuses_values !== undefined && refuses_values !== true && refuses_values !== "first") {
          throw new Error(
            `signatureProfiles.${id}.arguments[${index}].refusesValues must be true or "first"`,
          );
        }
        return {
          name: string(argument.name, `signatureProfiles.${id}.arguments[${index}].name`),
          required: argument.required,
          default: argument.default,
          accepts: string_array(
            argument.accepts,
            `signatureProfiles.${id}.arguments[${index}].accepts`,
          ),
          repeat: string(argument.repeat, `signatureProfiles.${id}.arguments[${index}].repeat`),
          refusesValues: refuses_values,
        };
      });
      return [
        id,
        {
          arguments: args,
          returns: string(raw.returns, `signatureProfiles.${id}.returns`),
          entryChecked: raw.entryChecked !== false,
        },
      ];
    }),
  );
}

/** A run of an Excel syntax line: punctuation, an ellipsis, or argument text. */
const SYNTAX_TOKEN = /(\[|\]|\(|\)|,\s*|\.\.\.|…|[^[\](),.…]+)/g;

/**
 * Inline code in a static table, classed as the docs build classes inline
 * code in pages (short code stays on one line).
 */
function inline_code(text: string): string {
  const class_name = text.length <= SHORT_CODE_LENGTH ? ` class="${SHORT_CODE_CLASS}"` : "";
  return `<code${class_name}>${html(text)}</code>`;
}

/** The top-level arguments of a syntax line: `[value2, ...]` and `lambda(row, col)` stay one argument. */
function syntax_arguments(arguments_text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < arguments_text.length; index++) {
    const char = arguments_text[index];
    if (char === "(" || char === "[") depth++;
    else if (char === ")" || char === "]") depth--;
    else if (char === "," && depth === 0) {
      parts.push(arguments_text.slice(start, index).trim());
      start = index + 1;
    }
  }
  parts.push(arguments_text.slice(start).trim());
  return parts.filter((part) => part !== "");
}

/**
 * A function's call syntax as Microsoft documents it (`AVERAGEIF(range,
 * criteria, [average_range])`), coloured with the site's code roles:
 * argument names as properties, brackets, commas and ellipses as punctuation.
 * Each argument is one unit, so a long line wraps between arguments, never
 * inside one; optional arguments and the trailing ellipsis are marked so they
 * read quieter.
 */
function excel_syntax_html(name: string, syntax: string, href?: string): string {
  const open = syntax.indexOf("(");
  const close = syntax.lastIndexOf(")");
  const arguments_text = open < 0 || close < open ? "" : syntax.slice(open + 1, close);
  const parts = syntax_arguments(arguments_text).map((argument) => {
    // Argument names are `<var>` elements; punctuation stays bare text in the
    // code element's punctuation colour.
    const tokens = [...argument.matchAll(SYNTAX_TOKEN)].map(([token]) =>
      /^[\w '-]+$/.test(token.trim()) && token.trim() !== ""
        ? `<var>${html(token)}</var>`
        : html(token),
    );
    const optional = argument.startsWith("[") || /^(?:…|\.\.\.)$/u.test(argument);
    return `<span class="sw-formula-arg"${optional ? " data-optional" : ""}>${tokens.join("")}</span>`;
  });
  // Search weighs the name like a page title: "XLOOKUP" finds the page that
  // defines it above pages that only mention it.
  const function_name = `<span class="sw-code-function" data-pagefind-weight="10">${html(name)}</span>`;
  const linked_name = href === undefined ? function_name : `<a href="${href}">${function_name}</a>`;
  return `<code class="sw-formula-syntax">${linked_name}(${parts.join(", ")})</code>`;
}

function parse_functions(value: unknown): FormulaRecord[] {
  if (!Array.isArray(value)) throw new Error("functions must be an array");
  return value.map((entry, index): FormulaRecord => {
    const formula = object(entry, `functions[${index}]`);
    const contract_status = string(formula.contractStatus, `functions[${index}].contractStatus`);
    if (contract_status !== "required-supported" && contract_status !== "supported") {
      throw new Error(`functions[${index}].contractStatus is unsupported: ${contract_status}`);
    }
    if (typeof formula.version !== "number")
      throw new Error(`functions[${index}].version must be numeric`);
    return {
      canonical: string(formula.canonical, `functions[${index}].canonical`),
      aliases: string_array(formula.aliases, `functions[${index}].aliases`),
      family: string(formula.family, `functions[${index}].family`),
      contractStatus: contract_status,
      signature: string(formula.signature, `functions[${index}].signature`),
      semantics: string(formula.semantics, `functions[${index}].semantics`),
      dialects: string(formula.dialects, `functions[${index}].dialects`),
      implementation: string(formula.implementation, `functions[${index}].implementation`),
      version: formula.version,
    };
  });
}

/** Flag bits of one generated built-in function row; core reads the same bits. */
const FUNCTION_FLAG_VOLATILE = 1;
const FUNCTION_FLAG_ANY_ARGUMENT_COUNT = 2;

/** An argument name from a part of a syntax line: `[sum_range]` is `sum_range`; a repeating `number1` is `number`. */
function excel_argument_name(part: string, repeating: boolean): string {
  const name = part.replaceAll(/[[\]]/g, "").trim();
  return repeating ? name.replace(/\d+$/, "") : name;
}

/** `instanceNum` as `instance_num`, for an argument the syntax line gives no single name. */
function snake_case(name: string): string {
  return name.replaceAll(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`);
}

/**
 * Excel's names for the arguments of a signature profile, read from the
 * function's syntax line: `VLOOKUP(lookup_value, table_array, col_index_num,
 * [range_lookup])`. A repeating argument takes the name of its first
 * occurrence without the number (`number1` is `number`), a repeating pair
 * both names (`criteria_range, criteria`), and an argument after the
 * repeating one the name at the same place from the end of the line. One the
 * line only hints at with an ellipsis goes on with the name before it.
 */
function excel_argument_names(args: readonly FormulaArgument[], syntax: string): string[] {
  const parts = syntax_arguments(
    syntax.slice(syntax.indexOf("(") + 1, syntax.lastIndexOf(")")),
  ).filter((part) => part !== "…");
  const repeating = args.findIndex((argument) => argument.repeat !== "once");
  const single = (part: string | undefined, argument: FormulaArgument, repeats = false) =>
    part === undefined || part.includes(",")
      ? snake_case(argument.name)
      : excel_argument_name(part, repeats);

  return args.map((argument, index) => {
    if (repeating < 0 || index < repeating) return single(parts[index], argument);
    if (index > repeating) return single(parts[parts.length - (args.length - index)], argument);
    if (argument.repeat !== "paired") return single(parts[index] ?? parts.at(-1), argument, true);

    const part = parts[index] ?? "";
    const pair = part.includes(",")
      ? syntax_arguments(part.replaceAll(/[[\]]/g, ""))
      : [part, parts[index + 1] ?? ""];
    return pair
      .slice(0, 2)
      .map((name) => excel_argument_name(name, true))
      .join(", ");
  });
}

/**
 * The explanation of each argument in `names`, two for a repeating pair.
 * Throws for an argument without one, and for one that names no argument.
 */
function argument_texts(
  name: string,
  names: readonly string[],
  entry: FormulaReferenceEntry,
): string[][] {
  const texts = entry.arguments ?? {};
  const parts = names.map((argument) => argument.split(", "));
  const known = new Set(parts.flat());

  const missing = [...known].filter((argument) => !texts[argument]);
  if (missing.length > 0) {
    throw new Error(`${REFERENCE_PATH}.${name}.arguments does not explain ${missing.join(", ")}`);
  }

  const unknown = Object.keys(texts).filter((argument) => !known.has(argument));
  if (unknown.length > 0) {
    throw new Error(`${REFERENCE_PATH}.${name}.arguments explains unknown ${unknown.join(", ")}`);
  }

  return parts.map((pair) => pair.map((argument) => texts[argument] ?? ""));
}

/**
 * The built-in function table that core loads on demand. Each signature
 * profile, family title, list of Excel argument names and argument text is
 * written once and rows refer to them by index, which keeps the module small.
 * `volatileNames` comes from the engine source; `reference` holds what formula
 * help says about each function and its arguments, and Excel's syntax line,
 * which names them.
 */
export function renderFunctionMetadata(
  inventoryValue: unknown,
  volatileNames: ReadonlySet<string>,
  reference: Readonly<Record<string, FormulaReferenceEntry>>,
): string {
  const inventory = object(inventoryValue, "formula inventory");
  const signatures = parse_signature_profiles(inventory.signatureProfiles);
  const families = record_map(inventory.families, "families");
  const family_ids = Object.keys(families);
  const signature_ids = Object.keys(signatures);
  const argument_names = new Map<string, number>();
  const text_indices = new Map<string, number>();
  const text_index = (text: string): number => {
    const index = text_indices.get(text) ?? text_indices.size;
    text_indices.set(text, index);
    return index;
  };

  const rows = parse_functions(inventory.functions).flatMap((formula) => {
    const family_index = family_ids.indexOf(formula.family);
    const profile_index = signature_ids.indexOf(formula.signature);
    const profile = signatures[formula.signature];
    const entry = reference[formula.canonical];
    if (family_index < 0 || profile === undefined || entry === undefined) {
      throw new Error(`Missing metadata for ${formula.canonical}`);
    }

    const excel_names = excel_argument_names(profile.arguments, entry.syntax);
    const names = JSON.stringify(excel_names);
    const names_index = argument_names.get(names) ?? argument_names.size;
    argument_names.set(names, names_index);

    const texts = argument_texts(formula.canonical, excel_names, entry).map((pair) =>
      pair.map(text_index),
    );

    const flags =
      (volatileNames.has(formula.canonical) ? FUNCTION_FLAG_VOLATILE : 0) |
      (profile.entryChecked ? 0 : FUNCTION_FLAG_ANY_ARGUMENT_COUNT);

    return [formula.canonical, ...formula.aliases].map((name) =>
      JSON.stringify([name, family_index, profile_index, flags, names_index, entry.summary, texts]),
    );
  });

  const family_titles = family_ids.map((id) =>
    JSON.stringify(string(families[id]?.title, `families.${id}.title`)),
  );
  const profiles = signature_ids.map((id) => {
    const signature = signatures[id];
    if (!signature) throw new Error(`Missing signature ${id}`);

    const profile = JSON.stringify({
      arguments: signature.arguments.map((argument) => ({
        types: argument.accepts,
        optional: !argument.required,
        repeating: argument.repeat !== "once",
        ...(argument.repeat === "paired" ? { paired: true } : {}),
        ...(argument.refusesValues === undefined ? {} : { refusesValues: argument.refusesValues }),
      })),
      returnKind: signature.returns,
    });
    // `bun fmt` drops these quotes from the built file, which the package build refuses as a change.
    return profile.replace(/"(\w+)":/g, "$1:");
  });

  return [
    "// Generated by scripts/function-metadata.ts from the formula contract inventory",
    "// and the engine's volatile functions; the summaries, Excel's argument names and",
    "// their explanations are from scripts/formula-reference.json. Core loads it on first use",
    "// only: from listFunctions(), formula help and Explain Formula, with the values",
    "// some arguments take, in the same chunk.",
    'import type { BuiltInFunctionTable } from "../functions/types.js";',
    "",
    'export { ARGUMENT_CHOICES } from "../functions/argument-choices.js";',
    "",
    "export const BUILT_IN_FUNCTIONS: BuiltInFunctionTable = {",
    `  families: [\n    ${family_titles.join(",\n    ")},\n  ],`,
    `  profiles: [\n    ${profiles.join(",\n    ")},\n  ],`,
    `  argumentNames: [\n    ${[...argument_names.keys()].join(",\n    ")},\n  ],`,
    `  argumentTexts: [\n    ${[...text_indices.keys()].map((text) => JSON.stringify(text)).join(",\n    ")},\n  ],`,
    `  functions: [\n    ${rows.join(",\n    ")},\n  ],`,
    "};",
    "",
  ].join("\n");
}

const REFERENCE_PATH = "scripts/formula-reference.json";

/** One function's reference text on its family page. */
export interface FormulaReferenceEntry {
  /** What the function does, in one line, written for these docs. */
  readonly summary: string;
  /** The call syntax with Excel's argument names, as Microsoft's function page gives it. */
  readonly syntax: string;
  /** What each argument means, by its name in the syntax line without a number; none for a call like `PI()`. */
  readonly arguments?: Readonly<Record<string, string>>;
}

/**
 * The summary and Excel call syntax of every formula function, keyed by
 * canonical name. Each syntax line names its own function.
 */
export async function loadFormulaReferenceEntries(
  root: string,
): Promise<Readonly<Record<string, FormulaReferenceEntry>>> {
  const value: unknown = JSON.parse(await readFile(resolve(root, REFERENCE_PATH), "utf8"));
  const entries = object(value, REFERENCE_PATH);
  for (const [name, entry_value] of Object.entries(entries)) {
    const entry = object(entry_value, `${REFERENCE_PATH}.${name}`);
    string(entry.summary, `${REFERENCE_PATH}.${name}.summary`);
    const syntax = string(entry.syntax, `${REFERENCE_PATH}.${name}.syntax`);
    if (!syntax.startsWith(`${name}(`) || !syntax.endsWith(")")) {
      throw new Error(`${REFERENCE_PATH}.${name}.syntax must be a call of ${name}: ${syntax}`);
    }
    const literals = syntaxLiterals(syntax.slice(name.length + 1, -1));
    if (literals.length > 0) {
      throw new Error(
        `${REFERENCE_PATH}.${name}.syntax must name its arguments, not give values: ${literals.join(", ")}`,
      );
    }
  }
  return entries as Record<string, FormulaReferenceEntry>;
}

/**
 * An argument name as Excel's syntax lines write them: lower-case words joined
 * by underscores (`sum_range`, `known_y's`, `number-chosen`), or a single
 * capital for the optional bounds of the beta distributions (`[A]`, `[B]`).
 */
const ARGUMENT_NAME = /^(?:[a-z][a-z0-9_'.-]*|[A-Z])$/;
/** A function argument written as its own call shape, as in `lambda(row, col)`. */
const LAMBDA_ARGUMENT = /lambda\(([^()]*)\)/g;

/**
 * The arguments of a syntax line that are not argument names: example values
 * such as numbers, quoted text or cell references, and prompt text.
 * @public `docs/test` checks the reference pages with it.
 */
export function syntaxLiterals(argumentsText: string): string[] {
  const names = argumentsText
    .replace(LAMBDA_ARGUMENT, (_, inner: string) => `lambda, ${inner}`)
    .split(/[,[\]]/)
    .map((part) => part.trim())
    .filter((part) => part !== "" && part !== "…");
  return names.filter((part) => !ARGUMENT_NAME.test(part));
}

export async function loadFormulaContractInventory(
  root: string,
  path = DEFAULT_INVENTORY_PATH,
): Promise<unknown> {
  const inventory: unknown = JSON.parse(await readFile(resolve(root, path), "utf8"));
  const validation = await validateFormulaContractRepository(root, inventory);
  if (validation.issues.length > 0) {
    throw new Error(`Formula registry drift:\n${validation.issues.join("\n")}`);
  }

  return inventory;
}

/**
 * A family's function table as static HTML, published apart from its page so
 * the page's script carries no table rows: the server render inlines it, and
 * a client-side navigation fetches it.
 */
interface FormulaTable {
  /** The family's route slug, which also names the table file. */
  readonly family: string;
  readonly html: string;
}

/** One generated formula reference page, relative to the docs content root. */
export interface FormulaReferencePage {
  readonly route: string;
  readonly content: string;
  /** The family's function table, on family pages. */
  readonly table?: FormulaTable;
}

const FORMULA_FUNCTIONS_ROUTE = "/docs/reference/formula-functions/";

/**
 * The formula function reference: an overview with the engine, limits and
 * unsupported categories, and one page per function family. A family page
 * carries only the contract profiles its own functions use.
 */
export function renderFormulaFunctionPages(
  inventoryValue: unknown,
  entries: Readonly<Record<string, FormulaReferenceEntry>>,
): FormulaReferencePage[] {
  const inventory = object(inventoryValue, "formula inventory");
  const contract = string(inventory.contract, "contract");
  if (contract !== "sheetwrite.formula-capabilities") {
    throw new Error(`unexpected formula contract: ${contract}`);
  }
  if (typeof inventory.version !== "number")
    throw new Error("formula inventory version must be numeric");

  const families = record_map(inventory.families, "families");
  const signatures = parse_signature_profiles(inventory.signatureProfiles);
  const semantics = record_map(inventory.semanticsProfiles, "semanticsProfiles");
  const dialects = record_map(inventory.dialectProfiles, "dialectProfiles");
  const implementations = record_map(inventory.implementationProfiles, "implementationProfiles");
  const functions = parse_functions(inventory.functions);
  if (!Array.isArray(inventory.unsupportedCategories)) {
    throw new Error("unsupportedCategories must be an array");
  }
  const unsupported = inventory.unsupportedCategories.map((entry, index) =>
    object(entry, `unsupportedCategories[${index}]`),
  );

  const duplicate_names = functions
    .map((formula) => formula.canonical)
    .filter((name, index, names) => names.indexOf(name) !== index);
  if (duplicate_names.length > 0)
    throw new Error(`duplicate formula names: ${duplicate_names.join(", ")}`);

  const required = functions.filter((formula) => formula.contractStatus === "required-supported");
  if (required.length !== REQUIRED_SUPPORTED_COUNT) {
    throw new Error(
      `formula documentation requires ${REQUIRED_SUPPORTED_COUNT} required-supported functions; found ${required.length}`,
    );
  }

  const undescribed = functions.filter((formula) => entries[formula.canonical] === undefined);
  if (undescribed.length > 0) {
    throw new Error(
      `${REFERENCE_PATH} has no entry for ${undescribed.map((formula) => formula.canonical).join(", ")}`,
    );
  }
  const canonical_names = new Set(functions.map((formula) => formula.canonical));
  const unknown = Object.keys(entries).filter((name) => !canonical_names.has(name));
  if (unknown.length > 0) {
    throw new Error(`${REFERENCE_PATH} describes unknown functions: ${unknown.join(", ")}`);
  }

  for (const formula of functions) {
    if (!families[formula.family])
      throw new Error(`${formula.canonical} has unknown family ${formula.family}`);
    if (!signatures[formula.signature]) {
      throw new Error(`${formula.canonical} has unknown signature ${formula.signature}`);
    }
    if (!semantics[formula.semantics]) {
      throw new Error(`${formula.canonical} has unknown semantics ${formula.semantics}`);
    }
    if (!dialects[formula.dialects]) {
      throw new Error(`${formula.canonical} has unknown dialect ${formula.dialects}`);
    }
    if (!implementations[formula.implementation]) {
      throw new Error(`${formula.canonical} has unknown implementation ${formula.implementation}`);
    }
  }

  const published_families = Object.entries(families).flatMap(([family_id, family]) => {
    const family_functions = functions.filter((formula) => formula.family === family_id);
    if (family_functions.length === 0) return [];
    return [
      {
        id: family_id,
        title: string(family.title, `families.${family_id}.title`),
        functions: family_functions,
      },
    ];
  });
  const family_route = (id: string): string => `${FORMULA_FUNCTIONS_ROUTE}${anchor(id)}/`;
  const entry_href = (formula: FormulaRecord): string =>
    function_page_href(formula.family, formula.canonical);
  const summary_of = (formula: FormulaRecord): string => entries[formula.canonical]?.summary ?? "";

  const overview = [
    "---",
    'title: "Formula functions"',
    'description: "Every formula function Sheetwrite runs, by category and from A to Z, and the functions it does not run."',
    "---",
    "",
    `Sheetwrite runs **${functions.length} functions**, all in the one engine, \`@sheetwrite/wasm\`. [Excel function coverage](/docs/reference/excel-function-coverage/) compares this list with every function in Excel.`,
    "",
    "## Functions by category",
    "",
    family_cards(published_families, { familyRoute: family_route, entryHref: entry_href }),
    "",
    "## Function index",
    "",
    "Every function from A to Z. Type a name to narrow the list.",
    "",
    // The open tag alone on its line starts an HTML block, so the filter is
    // not wrapped in a paragraph.
    `<FormulaReference family="${FUNCTION_INDEX}">`,
    "</FormulaReference>",
    "",
    "## Engine families",
    "",
    "- The engine loads its primary module first and each function family the first time a formula calls one of its functions. Until the family arrives, the formula shows `#GETTING_DATA`; it then recalculates. To load families up front, see [Engine families](/docs/start/engine-families/).",
    "- Formula assist suggests every function on this page, whether its family has loaded or not.",
    "- Numeric functions use binary64 arithmetic with function-specific domains and bounded numerical algorithms. Results do not promise unlimited tail accuracy or complete Excel, Google Sheets or OpenFormula parity.",
    "",
    "## Bounded evaluation contract",
    "",
    "- Parsing and dependency evaluation are each capped at 256 recursive levels. Range and matrix work is capped at 1,048,576 cells (one full column), 1,048,576 rows, 16,384 columns, and 64 MiB of value/intermediate storage; excess work returns an explicit formula error rather than truncating.",
    "- One dynamic-array recompute pass is capped at 2,000,000 cell operations. Spill installation is atomic and collision-checked; see [Dynamic arrays and spills](/docs/features/formulas/dynamic-arrays-and-spills/) for admission rules.",
    "- `LET` permits at most 126 bindings and 16,384 expanded AST nodes. Bindings are lexical, shadow outer bindings, and are expanded lazily, so unused reads, errors, and volatility do not become dependencies.",
    "- Generated text is capped at 16 MiB and bounded searches at 4,000,000 steps. Text case conversion and parsing are Unicode-aware and host-locale independent; `NUMBERVALUE` defaults to `.` decimal and `,` grouping separators unless supplied explicitly.",
    "- `IRR` and `RATE` use deterministic root solving: 14 bracket steps, at most 100 solve steps, fixed `1e-12` convergence tolerances, and a finite search domain. Non-convergence or an invalid domain returns `#NUM!`.",
    "",
    "These limits are ceilings, not speeds. [Formula engine performance](/docs/performance/formula-engine/) has the measured times.",
    "",
    "## Unsupported functions",
    "",
    "Some Excel functions need a network, a service or another file. Sheetwrite does not run them. It keeps the formula as written, so the workbook saves and opens again unchanged.",
    "",
    unsupported_list(unsupported),
    "",
    "`OFFSET`, `INDIRECT`, `RAND`, `RANDBETWEEN`, `TODAY` and `NOW` are volatile and recalculate after each edit. `OFFSET` and `INDIRECT` return references that can feed reference-taking functions or spill their values. `INDIRECT` reference text is not rewritten by fill, copy, or structural edits.",
    "",
  ];

  const index_html = function_index_html(
    [...functions].sort((left, right) => left.canonical.localeCompare(right.canonical)),
    { entryHref: entry_href, summaryOf: summary_of },
  );

  const family_pages = published_families.map((family): FormulaReferencePage => {
    const slug = anchor(family.id);
    // Each dialect profile that differs from Excel, with this family's functions that use it.
    const differences = [...new Set(family.functions.map((formula) => formula.dialects))].flatMap(
      (id) => {
        const dialect = dialects[id];
        if (dialect === undefined) return [];
        const members = family.functions.filter((formula) => formula.dialects === id);
        const [first] = members;
        if (first === undefined) return [];
        const { partial, notes } = excel_difference(first, dialect);
        return partial ? [{ id, names: members.map((formula) => formula.canonical), notes }] : [];
      },
    );
    const differing = new Set(differences.map((difference) => difference.id));
    const table_html = [
      '<section class="sw-formula-family"><table class="sw-formula-table"><thead><tr><th>Function and syntax</th><th>What it does</th></tr></thead><tbody>',
      ...family.functions.map((formula) => {
        const names = [formula.canonical, ...formula.aliases];
        const aliases = formula.aliases.map((name) => inline_code(name)).join(", ");
        const syntax = excel_syntax_html(
          formula.canonical,
          entries[formula.canonical]?.syntax ?? `${formula.canonical}()`,
          entry_href(formula),
        );
        const badges = differing.has(formula.dialects)
          ? `<a class="sw-formula-differs" href="#${difference_anchor(formula.dialects)}">Differs from Excel</a>`
          : "";
        return `<tr id="${function_anchor(formula.canonical)}" data-formula-name="${html(names.join(" "))}"><td>${syntax}${aliases ? `<small>Also ${aliases}</small>` : ""}${badges === "" ? "" : `<span class="sw-formula-badges">${badges}</span>`}</td><td class="sw-formula-summary">${html(summary_of(formula))}</td></tr>`;
      }),
      "</tbody></table></section>",
    ].join("");
    const lines = [
      "---",
      `title: ${JSON.stringify(`${family.title} functions`)}`,
      `headTitle: ${JSON.stringify(`Excel ${family.title.toLowerCase()} functions`)}`,
      `description: ${JSON.stringify(`Every Excel ${family.title.toLowerCase()} function Sheetwrite calculates, with its syntax and a one-line summary of what it does.`)}`,
      "---",
      "",
      `This page lists the ${family.functions.length} ${family.title.toLowerCase()} functions. The [formula functions overview](${FORMULA_FUNCTIONS_ROUTE}) has every category and an A to Z index.`,
      "",
      "## Functions",
      "",
      `<FormulaReference family="${slug}">`,
      "</FormulaReference>",
      "",
    ];
    if (differences.length > 0) {
      lines.push(
        "## Known differences",
        "",
        "Where these functions give a different result from Excel:",
        "",
        `<ul class="sw-formula-differences">${differences
          .map(
            (difference) =>
              `<li id="${difference_anchor(difference.id)}"><b>${html(difference.names.join(", "))}</b> ${note_html(difference.notes.join(" "))}</li>`,
          )
          .join("")}</ul>`,
        "",
      );
    }
    return {
      route: `reference/formula-functions/${slug}.md`,
      content: `${lines.join("\n").trimEnd()}\n`,
      table: { family: slug, html: `${table_html}\n` },
    };
  });

  return [
    {
      route: "reference/formula-functions.md",
      content: `${overview.join("\n").trimEnd()}\n`,
      table: { family: FUNCTION_INDEX, html: `${index_html}\n` },
    },
    ...family_pages,
  ];
}

/** A function's own page, under its family's page. */
function function_page_href(family: string, name: string): string {
  return `${FORMULA_FUNCTIONS_ROUTE}${anchor(family)}/${functionSlug(name)}/`;
}

/** How many related functions a function page links. */
const RELATED_LIMIT = 6;

/** What the function pages read besides the inventory and the reference text. */
export interface FunctionPageEvidence {
  /** The compatibility test set's checks of each function, by name. */
  readonly checks: ReadonlyMap<string, readonly ConformanceCase[]>;
  /** The engine family of each function a family module holds. */
  readonly engineFamilies: ReadonlyMap<string, string>;
  readonly volatileNames: ReadonlySet<string>;
}

/**
 * One page per function, under its family page. Related functions share the
 * function's family and, first, its semantics profile. Run after
 * `renderFormulaFunctionPages`, which validates the inventory.
 */
export function renderFunctionReferencePages(
  inventoryValue: unknown,
  entries: Readonly<Record<string, FormulaReferenceEntry>>,
  evidence: FunctionPageEvidence,
): FormulaReferencePage[] {
  const inventory = object(inventoryValue, "formula inventory");
  const families = record_map(inventory.families, "families");
  const signatures = parse_signature_profiles(inventory.signatureProfiles);
  const dialects = record_map(inventory.dialectProfiles, "dialectProfiles");
  const functions = parse_functions(inventory.functions);
  const summary_uses = new Map<string, number>();
  for (const formula of functions) {
    const summary = entries[formula.canonical]?.summary ?? "";
    summary_uses.set(summary, (summary_uses.get(summary) ?? 0) + 1);
  }

  return functions.map((formula): FormulaReferencePage => {
    const entry = entries[formula.canonical];
    const signature = signatures[formula.signature];
    const dialect = dialects[formula.dialects];
    if (entry === undefined || signature === undefined || dialect === undefined) {
      throw new Error(`Missing reference data for ${formula.canonical}`);
    }
    const names = excel_argument_names(signature.arguments, entry.syntax);
    const texts = argument_texts(formula.canonical, names, entry);
    const family_members = functions.filter(
      (other) => other.family === formula.family && other !== formula,
    );
    const related = [
      ...family_members.filter((other) => other.semantics === formula.semantics),
      ...family_members.filter((other) => other.semantics !== formula.semantics),
    ].slice(0, RELATED_LIMIT);
    const { partial, notes } = excel_difference(formula, dialect);
    const family_title = string(
      families[formula.family]?.title,
      `families.${formula.family}.title`,
    );
    return {
      route: `reference/formula-functions/${anchor(formula.family)}/${functionSlug(formula.canonical)}.md`,
      content: renderFunctionPage({
        name: formula.canonical,
        aliases: formula.aliases,
        summary: entry.summary,
        summaryShared: (summary_uses.get(entry.summary) ?? 0) > 1,
        syntaxHtml: excel_syntax_html(formula.canonical, entry.syntax),
        arguments: signature.arguments.map((argument, index) => ({
          name: names[index] ?? argument.name,
          description: (texts[index] ?? []).join(" "),
          required: argument.required,
          accepts: argument.accepts,
          repeat: argument.repeat,
          refusesValues: argument.refusesValues,
        })),
        returns: signature.returns,
        family: {
          title: family_title,
          href: `${FORMULA_FUNCTIONS_ROUTE}${anchor(formula.family)}/`,
        },
        excelDifferences: partial ? notes : [],
        volatile: evidence.volatileNames.has(formula.canonical),
        engineFamily: evidence.engineFamilies.get(formula.canonical),
        checks: evidence.checks.get(formula.canonical) ?? [],
        related: related.map((other) => ({
          name: other.canonical,
          href: function_page_href(other.family, other.canonical),
        })),
      }),
    };
  });
}

/** The table name of the overview's A to Z index (`<FormulaReference family>`). */
const FUNCTION_INDEX = "index";

/** The id of a function's row on its family page: `fn-sum`. */
function function_anchor(name: string): string {
  return `fn-${anchor(name)}`;
}

/** The id of one Excel difference on a family page. */
function difference_anchor(dialect: string): string {
  return `excel-difference-${anchor(dialect)}`;
}

interface FamilyLinks {
  readonly familyRoute: (id: string) => string;
  readonly entryHref: (formula: FormulaRecord) => string;
}

/** One card per family: what it is for, how many functions it has, and its most used ones. */
function family_cards(
  families: ReadonlyArray<{
    readonly id: string;
    readonly title: string;
    readonly functions: readonly FormulaRecord[];
  }>,
  links: FamilyLinks,
): string {
  const uncarded = families.filter((family) => FORMULA_FAMILY_CARDS[family.id] === undefined);
  if (uncarded.length > 0) {
    throw new Error(
      `docs/src/lib/formula-overview.ts has no card for ${uncarded.map((family) => family.id).join(", ")}`,
    );
  }
  const cards = Object.entries(FORMULA_FAMILY_CARDS).flatMap(([id, card]) => {
    const family = families.find((entry) => entry.id === id);
    if (family === undefined) {
      throw new Error(`docs/src/lib/formula-overview.ts has a card for unknown family ${id}`);
    }
    const total = family.functions.length;
    const common = card.common.map((name) => {
      const formula = family.functions.find((entry) => entry.canonical === name);
      if (formula === undefined)
        throw new Error(`The ${id} card names ${name}, not in that family`);
      return `<a href="${links.entryHref(formula)}">${html(name)}</a>`;
    });
    const href = links.familyRoute(id);
    return [
      `<li class="sw-function-family"><a class="sw-function-family__title" href="${href}">${inlineIcon(card.icon, "md")}<span>${html(family.title)}</span></a><p class="sw-function-family__purpose">${html(card.purpose)}</p><p class="sw-function-family__count">${total} functions</p><p class="sw-function-family__common">${common.join("")}</p><a class="sw-function-family__more" href="${href}">See all ${total}<span aria-hidden="true"> →</span></a></li>`,
    ];
  });
  return `<ul class="sw-function-families">${cards.join("")}</ul>`;
}

/** Every function from A to Z, one group per first letter, for the overview's filter. */
function function_index_html(
  sorted: readonly FormulaRecord[],
  links: Omit<FamilyLinks, "familyRoute"> & {
    readonly summaryOf: (formula: FormulaRecord) => string;
  },
): string {
  // The docs app type-checks this file against ES2022, which has no Map.groupBy.
  const letters = new Map<string, FormulaRecord[]>();
  for (const formula of sorted) {
    const letter = formula.canonical.charAt(0);
    letters.set(letter, [...(letters.get(letter) ?? []), formula]);
  }
  return [...letters]
    .map(
      ([letter, group]) =>
        `<section class="sw-formula-family sw-function-index"><h3>${html(letter)}</h3><ul>${group
          .map((formula) => {
            // The first sentence is enough to tell functions apart.
            const [summary = ""] = links.summaryOf(formula).split(/(?<=\.)\s/u);
            return `<li data-formula-name="${html([formula.canonical, ...formula.aliases].join(" "))}"><a href="${links.entryHref(formula)}">${html(formula.canonical)}</a><span>${html(summary)}</span></li>`;
          })
          .join("")}</ul></section>`,
    )
    .join("");
}

/** The unsupported categories in plain words: why, examples, what the cell shows, and where to read more. */
function unsupported_list(categories: readonly JsonObject[]): string {
  const items = categories.map((category, index) => {
    const id = string(category.id, `unsupportedCategories[${index}].id`);
    const group = UNSUPPORTED_FORMULA_GROUPS[id];
    if (group === undefined) {
      throw new Error(`docs/src/lib/formula-overview.ts does not describe unsupported group ${id}`);
    }
    const examples = string_array(category.examples, `unsupportedCategories[${index}].examples`);
    return `<li><p class="sw-unsupported__name">${html(group.name)}</p><p>${html(group.why)}</p><p class="sw-unsupported__facts"><span>Examples: ${html(examples.join(", "))}</span><span>The cell shows <code>${html(group.shows)}</code>${group.when === undefined ? "" : ` ${html(group.when)}`}</span></p><a class="sw-unsupported__more" href="${group.see.href}">${html(group.see.label)}</a></li>`;
  });
  return `<ul class="sw-unsupported">${items.join("")}</ul>`;
}

/** Navigation entries for the family pages, in inventory order. */
export function formulaFamilyNavigation(
  pages: readonly FormulaReferencePage[],
): Array<{ label: string; href: string }> {
  return pages.flatMap((page) => {
    const match = /^reference\/formula-functions\/([a-z0-9-]+)\.md$/.exec(page.route);
    const title = /^title: "(.*) functions"$/m.exec(page.content)?.[1];
    if (match === null || title === undefined) return [];
    return [{ label: title, href: `${FORMULA_FUNCTIONS_ROUTE}${match[1]}/` }];
  });
}

interface ExcelCoverageContext {
  readonly byName: ReadonlyMap<string, FormulaRecord>;
  readonly dialects: Record<string, JsonObject>;
  /** Contract scope text for names that are unsupported by design. */
  readonly exclusions: ReadonlyMap<string, string>;
  readonly seen: Set<string>;
  readonly summary: { supported: number; partial: number; missing: number };
}

function excel_difference(
  formula: FormulaRecord,
  dialect: JsonObject,
): {
  readonly partial: boolean;
  readonly notes: readonly string[];
} {
  const partial = dialect.excel === "divergent";
  const notes = string_array(dialect.divergences, `${formula.dialects}.divergences`)
    .map((note) => note.replace(/^Available only[^.]*\.\s*/u, ""))
    .filter((note) => note.length > 0);
  if (partial && notes.length === 0) {
    throw new Error(`${formula.canonical} needs an Excel difference`);
  }

  return { partial, notes };
}

function render_excel_coverage_row(value: unknown, context: ExcelCoverageContext): string {
  const entry = object(value, "Excel function");
  const name = string(entry.name, "Excel function name");
  const url = string(entry.url, `${name} URL`);
  if (!/^[A-Z][A-Z0-9.]*$/u.test(name) || context.seen.has(name)) {
    throw new Error(`Invalid or duplicate Excel function: ${name}`);
  }
  if (!url.startsWith("https://support.microsoft.com/")) {
    throw new Error(`Excel function ${name} must link to Microsoft Support`);
  }
  context.seen.add(name);

  const formula = context.byName.get(name);
  if (formula === undefined) {
    context.summary.missing++;
    const exclusion = context.exclusions.get(name);
    const note =
      exclusion === undefined ? "Not registered." : `Unsupported by design: ${exclusion}`;
    return `| [\`${name}\`](${url}) | Not supported | ${cell(note)} |`;
  }

  const dialect = context.dialects[formula.dialects];
  if (dialect === undefined) throw new Error(`${name} has unknown dialect ${formula.dialects}`);
  const { partial, notes } = excel_difference(formula, dialect);
  const status = partial ? "Partly supported" : "Supported";
  context.summary[partial ? "partial" : "supported"]++;

  const reference_link = `${FORMULA_FUNCTIONS_ROUTE}${anchor(formula.family)}/`;
  const alias = name === formula.canonical ? "" : `Alias of \`${formula.canonical}\`. `;
  const detail = notes.length > 0 ? `${notes.join(" ")} ` : "";
  return `| [\`${name}\`](${url}) | ${status} | ${cell(`${alias}${detail}[Reference](${reference_link})`)} |`;
}

function render_excel_coverage_families(
  families: readonly unknown[],
  context: ExcelCoverageContext,
): string[] {
  return families.flatMap((value, index) => {
    const family = object(value, `Excel catalog families[${index}]`);
    const title = string(family.title, `Excel catalog families[${index}].title`);
    if (!Array.isArray(family.functions)) throw new Error(`${title} functions must be an array`);

    return [
      `## ${title}`,
      "",
      "| Excel function | Sheetwrite | Notes and differences |",
      "| --- | --- | --- |",
      ...family.functions.map((entry) => render_excel_coverage_row(entry, context)),
      "",
    ];
  });
}

function unsupported_examples(value: unknown): Map<string, string> {
  if (!Array.isArray(value)) throw new Error("unsupportedCategories must be an array");

  return new Map(
    value.flatMap((entry, index) => {
      const category = object(entry, `unsupportedCategories[${index}]`);
      const scope = string(category.scope, `unsupportedCategories[${index}].scope`);
      return string_array(category.examples, `unsupportedCategories[${index}].examples`).map(
        (name) => [name, scope] as const,
      );
    }),
  );
}

/**
 * Compare Microsoft's pinned names with the registry-checked contract.
 * The catalog has no availability flags that could drift from the engine.
 */
export function renderExcelCoveragePage(
  inventoryValue: unknown,
  catalogValue: unknown,
  excelAgreement: ExcelAgreementCounts,
): FormulaReferencePage {
  const inventory = object(inventoryValue, "formula inventory");
  const functions = parse_functions(inventory.functions);
  const catalog = object(catalogValue, "Excel catalog");
  if (!Array.isArray(catalog.families)) throw new Error("Excel catalog families must be an array");

  const context: ExcelCoverageContext = {
    byName: new Map(
      functions.flatMap((formula) =>
        [formula.canonical, ...formula.aliases].map((name) => [name, formula] as const),
      ),
    ),
    dialects: record_map(inventory.dialectProfiles, "dialectProfiles"),
    exclusions: unsupported_examples(inventory.unsupportedCategories),
    seen: new Set<string>(),
    summary: { supported: 0, partial: 0, missing: 0 },
  };
  const family_lines = render_excel_coverage_families(catalog.families, context);
  const { seen, summary } = context;

  return {
    route: "reference/excel-function-coverage.md",
    content: [
      "---",
      'title: "Excel function coverage"',
      'description: "Every function in the pinned Microsoft Excel catalog, whether Sheetwrite runs it, and known differences."',
      "---",
      "",
      `This table covers **${seen.size} distinct Excel function names** from [Microsoft's category catalog](${string(catalog.source, "Excel catalog source")}), updated ${string(catalog.sourceUpdated, "Excel catalog sourceUpdated")} and retrieved ${string(catalog.retrievedOn, "Excel catalog retrievedOn")}. It includes compatibility names and add-in functions. It is a pinned catalog, not a claim to cover functions Microsoft adds after that date.`,
      "",
      `Sheetwrite has **${summary.supported} supported**, **${summary.partial} partly supported**, and **${summary.missing} not supported** names in this catalog. Aliases count as separate Excel names. Functions outside the catalog remain in the [function contract](${FORMULA_FUNCTIONS_ROUTE}).`,
      "",
      "## Results recorded from Excel",
      "",
      `Excel desktop calculated ${(excelAgreement.identical + excelAgreement.close + excelAgreement.different).toLocaleString("en")} formula checks of the [compatibility test set](/docs/reference/compatibility-results/), and each result is kept as the exact number Excel saved. Sheetwrite's result is **identical to the last bit in ${excelAgreement.identical.toLocaleString("en")}**, **within ${excelAgreement.closeUlps} units in the last place in ${excelAgreement.close.toLocaleString("en")}**, and **different in ${excelAgreement.different.toLocaleString("en")}**. Each function's page lists its known differences from Excel.`,
      "",
      "## How to read the table",
      "",
      "- Every function is in the one engine, `@sheetwrite/wasm`, and loads with its family; see [Engine families](/docs/start/engine-families/).",
      "- **Supported** means registered and implemented as its reference page describes. It does not mean complete Excel parity, array broadcasting for every scalar function, unlimited numerical precision, or reviewed external results.",
      "- **Partly supported** means implemented with a known Excel difference, marked as divergent in the formula contract. The row states the difference. Shared resource limits are documented in the [bounded evaluation contract](/docs/reference/formula-functions/#bounded-evaluation-contract).",
      "- **Not supported** means not registered; the call evaluates to `#NAME?`. **Unsupported by design** marks a name that Sheetwrite leaves out on purpose; see [unsupported functions](/docs/reference/formula-functions/#unsupported-functions). Other missing names are open gaps.",
      "- Availability and aliases come from the formula contract, checked against the Rust parser registry and the engine's analysis registries every time this page is generated or checked. The Microsoft catalog stores names, categories and source links only.",
      "- To refresh the baseline, update `scripts/excel-functions.json` from the linked Microsoft catalog. Keep one row per name, split compound names, omit the featured-function duplicates, and prefer a function's current category over its compatibility duplicate. Run `bun run docs:generate`, then `bun run docs:check`.",
      "- Reviewed external workbook results are separate from registry coverage; see [compatibility results](/docs/reference/compatibility-results/).",
      "",
      ...family_lines,
    ].join("\n"),
  };
}
