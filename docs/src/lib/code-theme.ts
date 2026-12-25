import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";

import { ExpressiveCodeTheme } from "@expressive-code/core";
import type { RehypeExpressiveCodeOptions } from "rehype-expressive-code";

import { CODE_ROLES, type CodeRole } from "./code-roles.ts";
import { type SiteTheme, themeTokens, tokenColour } from "./design-tokens.ts";

type ShikiOptions = Exclude<NonNullable<RehypeExpressiveCodeOptions["shiki"]>, boolean>;
/** One entry of Expressive Code's `shiki.langs`. */
export type ShikiLanguageInput = NonNullable<ShikiOptions["langs"]>[number];
/** One TextMate grammar Shiki registers; the plain-object form of a language input. */
type ShikiLanguage = Extract<ShikiLanguageInput, { scopeName: string }>;

/**
 * The site's code theme, built at build time from the `--sw-code-*` tokens.
 * Light and dark are one theme: each syntax role keeps its hue in both modes
 * and only the lightness changes, so a reader who switches themes sees the
 * same colour for the same kind of token.
 */

/**
 * TextMate scopes for each role, covering TS, JS, JSX, Vue, Svelte, shell,
 * JSON, CSS, HTML and the spreadsheet formula grammar below. A more specific
 * scope wins over a shorter one, so `keyword.operator` stays punctuation while
 * `keyword` is a keyword.
 */
const ROLE_SCOPES: Readonly<Record<CodeRole, readonly string[]>> = {
  comment: ["comment", "punctuation.definition.comment"],
  keyword: [
    "keyword",
    "storage",
    "keyword.operator.new",
    "keyword.operator.expression",
    "keyword.operator.logical.python",
    "variable.language",
    "keyword.control.directive",
  ],
  function: [
    "entity.name.function",
    "support.function",
    "meta.function-call entity.name.function",
    "entity.name.command",
    "entity.other.attribute-name.class.css",
    "entity.other.attribute-name.id.css",
    "support.function.formula",
  ],
  string: [
    "string",
    "punctuation.definition.string",
    "support.constant.property-value",
    "markup.inline.raw",
  ],
  number: [
    "constant.numeric",
    "constant.language",
    "constant.character",
    "keyword.other.unit",
    "constant.language.error.formula",
  ],
  type: [
    "entity.name.type",
    "entity.name.class",
    "support.type",
    "support.class",
    "entity.other.inherited-class",
    "entity.name.tag",
    "support.class.component",
    "variable.other.reference.formula",
  ],
  property: [
    "variable.other.property",
    "variable.other.object.property",
    "variable.object.property",
    "meta.object-literal.key",
    "support.type.property-name",
    "entity.other.attribute-name",
    "constant.other.option",
    "entity.name.sheet.formula",
  ],
  punctuation: [
    "punctuation",
    "meta.brace",
    "keyword.operator",
    "storage.type.function.arrow",
    "punctuation.definition.tag",
  ],
};

/** What a reader looks for first; the weight also tells numbers from strings, which share a hue. */
const STRONG_ROLES: ReadonlySet<CodeRole> = new Set(["keyword", "function", "number"]);

function code_colour(tokens: ReadonlyMap<string, string>, role: string): string {
  return tokenColour(tokens, `--sw-code-${role}`);
}

function build_theme(theme: SiteTheme): ExpressiveCodeTheme {
  const tokens = themeTokens(theme);
  const background = code_colour(tokens, "bg");
  const foreground = code_colour(tokens, "fg");
  return new ExpressiveCodeTheme({
    name: `sheetwrite-${theme}`,
    type: theme,
    colors: {
      "editor.background": background,
      "editor.foreground": foreground,
      "editor.selectionBackground": code_colour(tokens, "line-highlight"),
    },
    settings: [
      { settings: { foreground, background } },
      ...CODE_ROLES.map((role) => ({
        name: role,
        scope: [...ROLE_SCOPES[role]],
        settings: {
          foreground: code_colour(tokens, role),
          ...(STRONG_ROLES.has(role) && { fontStyle: "bold" }),
        },
      })),
    ],
  });
}

/** The light and dark variants of the site's code theme. */
export function siteCodeThemes(): ExpressiveCodeTheme[] {
  return [build_theme("light"), build_theme("dark")];
}

/** A cell or range reference: `A1`, `$B$2`, `A1:C9`, `A:A`, `1:1`, `A2#`. */
const CELL_REFERENCE =
  "\\$?[A-Za-z]{1,3}\\$?[0-9]+(?::\\$?[A-Za-z]{1,3}\\$?[0-9]+)?#?|\\$?[A-Za-z]{1,3}:\\$?[A-Za-z]{1,3}|\\$?[0-9]+:\\$?[0-9]+";

/**
 * A TextMate grammar for spreadsheet formulas, as fenced with ```formula in
 * Markdown: functions, cell and range references, sheet prefixes, strings,
 * numbers, booleans, error values and operators. A leading `A1:` cell label
 * reads as a reference, so `A1: =A1+B1` highlights as written in the docs.
 */
export const FORMULA_LANGUAGE = {
  name: "formula",
  scopeName: "source.formula",
  aliases: ["excel"],
  patterns: [
    { include: "#string" },
    { include: "#sheet" },
    { include: "#error" },
    { include: "#boolean" },
    { include: "#function" },
    { include: "#reference" },
    { include: "#number" },
    { include: "#operator" },
    { include: "#punctuation" },
  ],
  repository: {
    string: {
      name: "string.quoted.double.formula",
      begin: '"',
      end: '"(?!")',
      patterns: [{ name: "constant.character.escape.formula", match: '""' }],
    },
    sheet: {
      name: "entity.name.sheet.formula",
      match: "(?:'[^']+'|[A-Za-z_][A-Za-z0-9_.]*)!",
    },
    error: {
      name: "constant.language.error.formula",
      match: "#(?:N/A|REF!|DIV/0!|VALUE!|NAME\\?|NUM!|NULL!|SPILL!|CALC!|GETTING_DATA)",
    },
    boolean: { name: "constant.language.boolean.formula", match: "\\b(?:TRUE|FALSE)\\b" },
    function: {
      name: "support.function.formula",
      match: "\\b[A-Za-z_][A-Za-z0-9_.]*(?=\\()",
    },
    reference: {
      name: "variable.other.reference.formula",
      match: `(?<![A-Za-z0-9_.])(?:${CELL_REFERENCE})(?![A-Za-z0-9_(])`,
    },
    number: {
      name: "constant.numeric.formula",
      match: "(?<![A-Za-z_])[0-9]+(?:\\.[0-9]+)?(?:[eE][+-]?[0-9]+)?%?",
    },
    operator: { name: "keyword.operator.formula", match: "<>|<=|>=|[-+*/^&=<>%@:]" },
    punctuation: { name: "punctuation.separator.formula", match: "[(),;{}]" },
  },
};

/** TypeScript grammar rules a class or interface body is made of. */
const CLASS_MEMBER_RULES = [
  "comment",
  "decorator",
  "method-declaration",
  "indexer-declaration",
  "field-declaration",
  "string",
  "type-annotation",
  "variable-initializer",
  "access-modifier",
  "property-accessor",
  "async-modifier",
  "expression",
  "punctuation-comma",
  "punctuation-semicolon",
];

/**
 * TypeScript read as the inside of a class or interface, for API pages that
 * show one member per fence (```ts-member). Plain TypeScript reads a lone
 * `readonly store: Store;` as a labelled statement and leaves it uncoloured;
 * this grammar gives modifiers, properties, methods and types their roles.
 */
const TS_MEMBER_GRAMMAR: ShikiLanguage = {
  name: "ts-member",
  scopeName: "source.ts.member",
  embeddedLangs: ["typescript"],
  patterns: CLASS_MEMBER_RULES.map((rule) => ({ include: `source.ts#${rule}` })),
};

/**
 * TypeScript read as a type, for API pages that show one variant of a union
 * per fence (```ts-type). Plain TypeScript reads a lone `number` or
 * `{ error: string }` as an expression and leaves its names uncoloured.
 */
const TS_TYPE_GRAMMAR: ShikiLanguage = {
  name: "ts-type",
  scopeName: "source.ts.type",
  embeddedLangs: ["typescript"],
  patterns: [{ include: "source.ts#type" }],
};

/**
 * The packages between the docs and Shiki's bundled grammars, outermost
 * first. `ts-member` and `ts-type` embed TypeScript, and Shiki registers an
 * embedded language only together with its grammar, so the docs load the
 * exact grammar Expressive Code's own Shiki ships.
 */
const SHIKI_DEPENDENCY_CHAIN = [
  "rehype-expressive-code",
  "expressive-code",
  "@expressive-code/plugin-shiki",
  "shiki",
];

function bundled_type_script_grammar_url(): string {
  let resolved = createRequire(import.meta.url).resolve(SHIKI_DEPENDENCY_CHAIN[0] ?? "");
  for (const next of SHIKI_DEPENDENCY_CHAIN.slice(1)) {
    resolved = createRequire(resolved).resolve(next);
  }
  return pathToFileURL(createRequire(resolved).resolve("@shikijs/langs/typescript")).href;
}

/** `ts-member` and `ts-type`, loaded with the TypeScript grammar they build on. */
export function typeScriptFragmentLanguages(): ShikiLanguageInput {
  const typescript_url = bundled_type_script_grammar_url();
  return async () => {
    // The grammar is not a docs dependency; its path is resolved through Shiki at run time.
    const typescript: { default: ShikiLanguage[] } = await import(typescript_url);
    return [...typescript.default, TS_MEMBER_GRAMMAR, TS_TYPE_GRAMMAR];
  };
}
