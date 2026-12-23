/**
 * A type as a sheet: one row for each option, member or argument, with its
 * type in readable words, its default and what it does. A row that holds more
 * opens in place: the rest of its text, the fields of the type it names, or
 * the arguments its function is called with.
 *
 * `readTypeField` reads a row from the declaration's syntax tree;
 * `renderTypeTable` draws the rows. What a named type holds, and where its
 * page is, comes from the caller (docs-api.ts), which has every export.
 */
import { type Node, type SourceFile, SyntaxKind } from "typescript/ast";
import {
  isArrayTypeNode,
  isFunctionTypeNode,
  isGetAccessorDeclaration,
  isLiteralTypeNode,
  isMethodDeclaration,
  isMethodSignatureDeclaration,
  isParameterDeclaration,
  isParenthesizedTypeNode,
  isPropertyDeclaration,
  isPropertySignatureDeclaration,
  isTypeLiteralNode,
  isTypeOperatorNode,
  isTypeReferenceNode,
  isUnionTypeNode,
} from "typescript/ast/is";

import { apiAnchor as anchor } from "../docs/src/lib/api-page-slugs.js";
import { html } from "./evidence-format.js";

type WordRole = "say" | "string" | "number" | "type" | "property" | "punctuation";

/** A piece of a type as a reader says it. */
export interface TypeWord {
  readonly text: string;
  readonly role: WordRole;
}

/** What a row can open: a named type's fields, fields written in place, or a function's arguments. */
type TypeGroup =
  | { readonly kind: "named"; readonly name: string; readonly isPartial: boolean }
  | { readonly kind: "fields"; readonly fields: readonly TypeField[] }
  | { readonly kind: "arguments"; readonly fields: readonly TypeField[] };

export interface TypeField {
  readonly name: string;
  readonly words: readonly TypeWord[];
  readonly groups: readonly TypeGroup[];
  readonly isOptional: boolean;
  readonly isReadonly: boolean;
  /** The row in TypeScript, on one line. */
  readonly plain: string;
}

const word = (text: string, role: WordRole): TypeWord => ({ text, role });

/** `"a", "b" or "c"`. */
function choices(parts: readonly (readonly TypeWord[])[]): TypeWord[] {
  return parts.flatMap((part, index) => [
    ...(index === 0 ? [] : [word(index === parts.length - 1 ? " or " : ", ", "say")]),
    ...part,
  ]);
}

function comma_separated(parts: readonly TypeWord[]): TypeWord[] {
  return parts.flatMap((part, index) => (index === 0 ? [part] : [word(", ", "punctuation"), part]));
}

/** Reads the types of one source file; what a type can open is added to `groups`. */
class TypeReader {
  constructor(private readonly file: SourceFile) {}

  private text(node: Node): string {
    return node.getText(this.file).replace(/\s+/g, " ").trim();
  }

  field(node: Node): TypeField | undefined {
    if (
      !(
        isPropertySignatureDeclaration(node) ||
        isPropertyDeclaration(node) ||
        isMethodSignatureDeclaration(node) ||
        isMethodDeclaration(node) ||
        isGetAccessorDeclaration(node) ||
        isParameterDeclaration(node)
      )
    ) {
      return undefined;
    }
    const groups: TypeGroup[] = [];
    const is_method = isMethodSignatureDeclaration(node) || isMethodDeclaration(node);
    const words = is_method
      ? this.call(node.parameters, node.type, groups)
      : node.type === undefined
        ? [word("unknown", "type")]
        : this.type(node.type, groups);
    const plain = this.text(node).replace(/;$/, "");
    const rest = isParameterDeclaration(node) && node.dotDotDotToken !== undefined ? "..." : "";
    return {
      name: rest + this.text(node.name).replace(/^["']|["']$/g, ""),
      words,
      groups,
      isOptional:
        rest !== "" ||
        ("questionToken" in node && node.questionToken !== undefined) ||
        /^[^:(]*\?/.test(plain),
      isReadonly: /^readonly\s/.test(plain),
      plain,
    };
  }

  call(parameters: Iterable<Node>, returns: Node | undefined, groups: TypeGroup[]): TypeWord[] {
    const fields = [...parameters].flatMap((parameter) => this.field(parameter) ?? []);
    if (fields.length > 0) groups.push({ kind: "arguments", fields });
    return [
      word("(", "punctuation"),
      ...comma_separated(fields.map((field) => word(field.name, "property"))),
      word(") → ", "punctuation"),
      // What a function gives back is read, not written: the row doesn't open it.
      ...(returns === undefined ? [word("nothing", "say")] : this.type(returns, [])),
    ];
  }

  type(node: Node, groups: TypeGroup[]): TypeWord[] {
    if (isParenthesizedTypeNode(node)) return this.type(node.type, groups);
    if (isUnionTypeNode(node))
      return choices([...node.types].map((each) => this.type(each, groups)));
    if (node.kind === SyntaxKind.BooleanKeyword) {
      return choices([[word("true", "number")], [word("false", "number")]]);
    }
    if (node.kind === SyntaxKind.VoidKeyword) return [word("nothing", "say")];
    if (isLiteralTypeNode(node)) {
      const text = this.text(node);
      return [word(text, /^["'`]/.test(text) ? "string" : "number")];
    }
    if (isArrayTypeNode(node)) {
      const element = this.type(node.elementType, groups);
      const is_several = isParenthesizedTypeNode(node.elementType);
      return is_several
        ? [word("list of ", "say"), ...element]
        : [...element, word("[]", "punctuation")];
    }
    // `readonly T[]`: nobody has to know to pass one.
    if (isTypeOperatorNode(node) && node.operator === SyntaxKind.ReadonlyKeyword) {
      return this.type(node.type, groups);
    }
    if (isFunctionTypeNode(node)) return this.call(node.parameters, node.type, groups);
    if (isTypeLiteralNode(node)) return this.literal(node, groups);
    if (isTypeReferenceNode(node)) return this.reference(node, groups);
    return [word(this.text(node), "type")];
  }

  private literal(node: Node & { members: Iterable<Node> }, groups: TypeGroup[]): TypeWord[] {
    const fields = [...node.members].flatMap((member) => this.field(member) ?? []);
    if (fields.length === 0) return [word(this.text(node), "type")];
    groups.push({ kind: "fields", fields });
    return [
      word("{ ", "punctuation"),
      ...comma_separated(fields.map((field) => word(field.name, "property"))),
      word(" }", "punctuation"),
    ];
  }

  private reference(
    node: Node & { typeName: Node; typeArguments?: Iterable<Node> },
    groups: TypeGroup[],
  ): TypeWord[] {
    const name = this.text(node.typeName);
    const [first, second] = node.typeArguments ?? [];
    if (first === undefined) {
      groups.push({ kind: "named", name, isPartial: false });
      return [word(name, "type")];
    }
    if (name === "Array" || name === "ReadonlyArray") {
      return [...this.type(first, groups), word("[]", "punctuation")];
    }
    if (name === "Partial") {
      const inner: TypeGroup[] = [];
      const words = this.type(first, inner);
      groups.push(
        ...inner.map((group) => (group.kind === "named" ? { ...group, isPartial: true } : group)),
      );
      return [word("fields of ", "say"), ...words];
    }
    if (name === "Promise") return [word("promise of ", "say"), ...this.type(first, groups)];
    if (name === "Record" && second !== undefined) {
      return [
        word("{ ", "punctuation"),
        word("name", "property"),
        word(": ", "punctuation"),
        ...this.type(second, groups),
        word(" }", "punctuation"),
      ];
    }
    groups.push({ kind: "named", name, isPartial: false });
    return [word(this.text(node), "type")];
  }
}

/** One member, option or argument as a row; undefined for a constructor or an index signature. */
export function readTypeField(node: Node, file: SourceFile): TypeField | undefined {
  return new TypeReader(file).field(node);
}

/** One case of a union of objects: `"set"` and what it takes beside its name. */
export interface TypeCase {
  readonly name: string;
  readonly field: TypeField;
}

/**
 * The cases of a union whose every variant is an object that starts with the
 * literal it is told apart by; undefined for any other union.
 */
export function readTypeCases(
  variants: Iterable<Node>,
  file: SourceFile,
): readonly TypeCase[] | undefined {
  const reader = new TypeReader(file);
  const cases: TypeCase[] = [];
  let key: string | undefined;
  for (const variant of variants) {
    if (!isTypeLiteralNode(variant)) return undefined;
    const [own, ...fields] = [...variant.members].flatMap((member) => reader.field(member) ?? []);
    const [value] = own?.words ?? [];
    if (own === undefined || own.words.length !== 1 || value?.role !== "string") return undefined;
    if (key !== undefined && key !== own.name) return undefined;
    key = own.name;
    cases.push({
      name: value.text,
      field: {
        name: value.text,
        words: comma_separated(
          fields.map((field) =>
            word(field.isOptional ? `[${field.name}]` : field.name, "property"),
          ),
        ),
        groups: fields.length === 0 ? [] : [{ kind: "fields", fields }],
        isOptional: false,
        isReadonly: false,
        plain: variant.getText(file).replace(/\s+/g, " ").trim(),
      },
    });
  }
  // Two variants can share a name; each needs its own row, and one name can't have two.
  return new Set(cases.map(({ name }) => name)).size === cases.length && cases.length > 1
    ? cases
    : undefined;
}

/** A return type in words. */
export function readTypeWords(node: Node, file: SourceFile): TypeWord[] {
  return new TypeReader(file).type(node, []);
}

/** A type in words, and what it can open. */
export interface TypeMeaning {
  readonly words: readonly TypeWord[];
  readonly groups: readonly TypeGroup[];
}

/** The type an alias stands for. */
export function readTypeMeaning(node: Node, file: SourceFile): TypeMeaning {
  const groups: TypeGroup[] = [];
  return { words: new TypeReader(file).type(node, groups), groups };
}

/** What the caller knows about an exported type that a row names. */
export interface NamedType {
  readonly route: string;
  /** Its fields, when it is a plain object of options; empty when its page has to be read. */
  readonly fields: readonly TypeField[];
  /** What the name stands for, when that says more than the name: a few values, a function. */
  readonly meaning?: TypeMeaning;
  /** A field's comment. */
  readonly documentation: (field: string) => string | undefined;
  /** The first sentence of the type's own comment. */
  readonly summary: string | undefined;
}

export interface TypeTableContext {
  readonly named: (name: string) => NamedType | undefined;
  /** Inline Markdown and `{@link}` as HTML. */
  readonly prose: (text: string) => string;
  /** What a field of this name means wherever it has no comment, such as the `sheet` of every operation. */
  readonly common?: Readonly<Record<string, string>>;
}

/** The columns of a table: a type's fields, or the cases of a union and what each takes. */
export type TypeTableForm = "fields" | "cases";

/** A column is left out when no row has anything in it. */
type TableForm = TypeTableForm | "bare";

/** A row's comment: the first sentence for the closed row, the rest, and the default. */
interface RowText {
  readonly about: string;
  readonly more: string;
  readonly standard: string | undefined;
}

const DEFAULT_TAG = /(?:^|\n)@default(?:Value)?\s+([^\n]+)/;

/** A default as a comment writes it: code, a quoted word, a number with its unit, or a few words. */
const WRITTEN =
  '(`[^`]+`|"[^"]+"|[\\d][\\d,.]*(?<![,.])(?: (?:MiB|KiB|ms|px|rows))?|[^`".;:()]{1,28}?)';
/**
 * The ways a comment names the default. The first group is what the sentence
 * loses, since the default has its own column; the last is the default.
 */
const WRITTEN_DEFAULTS = [
  // `(default false)`, `(default false: substring)` keeps its explanation.
  new RegExp(`(\\s*\\(default:?\\s+${WRITTEN}\\))`),
  new RegExp(`(\\s*\\(defaults to\\s+${WRITTEN}\\))`),
  // `…; defaults to 6.` and `…; default: the active cell.`
  new RegExp(`([;,]\\s+default(?:s to|:)?\\s+${WRITTEN})(?=[.;]|$)`),
  // `Defaults to 6; use 0 to turn it off.` keeps what follows.
  new RegExp(`((?:^|\\s)Defaults to\\s+${WRITTEN};)(?=\\s)`),
  // A sentence of its own: `Defaults to 6.`
  new RegExp(`((?:^|\\s)Defaults to\\s+${WRITTEN}\\.)(?=\\s|$)`),
  /(\s*\((on|off) by default\))/,
] as const;
/** `"rows"` (the default): the sentence needs the word, so it keeps it. */
const NAMED_DEFAULT = /(`[^`]+`|"[^"]+")\s*(?:\((?:the )?default\)|,\s+the\s+default\))/;

function written_default(text: string): { text: string; standard: string } | undefined {
  for (const pattern of WRITTEN_DEFAULTS) {
    const match = pattern.exec(text);
    const [, phrase = "", standard = ""] = match ?? [];
    if (match !== null && standard !== "") {
      const rest = text.replace(phrase, "").trim();
      // What followed the phrase may now start a sentence.
      const cut = match.index + 1;
      const follows = rest.slice(cut, cut + 1);
      const is_start = phrase.endsWith(";");
      return {
        text: is_start
          ? `${rest.slice(0, cut)}${follows.toUpperCase()}${rest.slice(cut + 1)}`
          : rest,
        standard: as_code(standard),
      };
    }
  }
  const named = NAMED_DEFAULT.exec(text)?.[1];
  return named === undefined ? undefined : { text, standard: as_code(named) };
}

/** A value is code; "the active cell" is words. */
function as_code(standard: string): string {
  return /^(?:true|false|null|"[^"]*"|\d[\d,.]*)$/.test(standard) ? `\`${standard}\`` : standard;
}

/**
 * The text up to the first match of `end` that lies outside code: a full
 * stop or a question mark between backticks ends no sentence.
 */
export function sentenceUntil(text: string, end: RegExp): string | undefined {
  for (const { index } of text.matchAll(end)) {
    const sentence = text.slice(0, index + 1);
    if ((sentence.split("`").length - 1) % 2 === 0) return sentence;
  }
  return undefined;
}

export function rowText(documentation: string): RowText {
  const tagged = DEFAULT_TAG.exec(documentation)?.[1]?.trim();
  const prose = documentation
    .replace(DEFAULT_TAG, "")
    .replace(/\s*\n\s*/g, " ")
    .trim();
  const written = tagged === undefined ? written_default(prose) : undefined;
  const { text, standard } = written ?? { text: prose, standard: tagged };
  const about = sentenceUntil(text, /[.!?](?=\s+[A-Z`{(]|$)/g) ?? text;
  return { about, more: text.slice(about.length).trim(), standard };
}

/** Rows inside rows, at most: what lies deeper is on the named type's own page. */
const DEEPEST_LEVEL = 2;
/** The longest text a row shows without opening, in characters: about three lines. */
const LONGEST_ROW_TEXT = 170;
/** A type with more fields than this is read on its own page. */
const MOST_NESTED_FIELDS = 45;

export interface TypeRow {
  readonly id: string;
  readonly field: TypeField;
  readonly documentation: string | undefined;
  /** More about the row than its comment's text, as Markdown blocks: examples, what it throws. */
  readonly extra?: string;
  /** A hidden heading that search links to. */
  readonly searchAnchor?: string;
  /** Pagefind's weight of the row. */
  readonly weight?: number;
}

export interface TypeRowGroup {
  /** The heading over the rows, and its id. */
  readonly title?: string;
  readonly id?: string;
  readonly rows: readonly TypeRow[];
  /** Whether the reader is given these, such as the functions of a grid, and writes none of them. */
  readonly isGiven?: boolean;
}

function word_html(piece: TypeWord, context: TypeTableContext): string {
  const text = html(piece.text);
  const name = /^[A-Za-z_$][\w$]*$/.test(piece.text) ? piece.text : undefined;
  const target = piece.role === "type" && name !== undefined ? context.named(name) : undefined;
  return target === undefined
    ? `<span class="tok-${piece.role}">${text}</span>`
    : `<a class="tok-type" href="${target.route}">${text}</a>`;
}

/** The type with each name replaced by what it stands for, when that says more. */
function in_full({ words, groups }: TypeMeaning, context: TypeTableContext): TypeMeaning {
  return {
    words: words.flatMap((piece) =>
      piece.role === "type" ? (context.named(piece.text)?.meaning?.words ?? [piece]) : [piece],
    ),
    groups: groups.flatMap((group) =>
      group.kind === "named" ? (context.named(group.name)?.meaning?.groups ?? [group]) : [group],
    ),
  };
}

export function wordsHtml(words: readonly TypeWord[], context: TypeTableContext): string {
  return in_full({ words, groups: [] }, context)
    .words.map((piece) => word_html(piece, context) + (piece.role === "punctuation" ? "<wbr>" : ""))
    .join("");
}

function standard_html(field: TypeField, standard: string | undefined, is_given: boolean): string {
  // What a function is handed, nobody has to write.
  if (is_given || field.isReadonly) return "";
  if (!field.isOptional) return '<span class="tok-say">required</span>';
  if (standard === undefined) return "";
  const code = /^`([^`]+)`$/.exec(standard)?.[1];
  if (code === undefined) return `<span class="tok-say">${html(standard)}</span>`;
  return `<code class="tok-${/^["']/.test(code) ? "string" : "number"}">${html(code)}</code>`;
}

interface OpenGroup {
  readonly title: string;
  readonly rows: readonly TypeRow[];
  readonly isGiven: boolean;
}

function open_groups(
  row: TypeRow,
  level: number,
  is_given: boolean,
  parameters: ReadonlyMap<string, string>,
  context: TypeTableContext,
): OpenGroup[] {
  if (level >= DEEPEST_LEVEL) return [];
  return in_full(row.field, context).groups.flatMap((group): OpenGroup[] => {
    const nested = (
      fields: readonly TypeField[],
      documentation: (field: string) => string | undefined,
    ): TypeRow[] =>
      fields.map((field) => ({
        // A dot, which no name has: `x.id` inside `transaction` is not the field `xId`.
        id: `${row.id}.${anchor(field.name)}`,
        field,
        documentation: documentation(field.name),
      }));
    if (group.kind === "named") {
      const named = context.named(group.name);
      if (named === undefined || named.fields.length === 0) return [];
      if (named.fields.length > MOST_NESTED_FIELDS) return [];
      const fields = group.isPartial
        ? named.fields.map((field) => ({ ...field, isOptional: true }))
        : named.fields;
      return [
        {
          title: `Fields of <a href="${named.route}"><code>${html(group.name)}</code></a>`,
          rows: nested(fields, named.documentation),
          isGiven: is_given,
        },
      ];
    }
    if (group.kind === "arguments") {
      return [
        {
          title: "The function is called with",
          rows: nested(group.fields, (name) => parameters.get(name)),
          isGiven: true,
        },
      ];
    }
    return [
      {
        title: "",
        rows: nested(group.fields, (name) => context.common?.[name]),
        isGiven: is_given,
      },
    ];
  });
}

const PARAMETER_TAG = /(?:^|\n)@param\s+([\w$.]+)\s*(?:-\s*)?((?:(?!\n@)[\s\S])*)/g;
/** Tags whose text the page shows elsewhere, or not at all. */
const OTHER_TAGS = /(?:^|\n)@(?!default)(?:\w+)(?:(?!\n@)[\s\S])*/g;

function row_html(
  row: TypeRow,
  level: number,
  parent: string | undefined,
  is_given: boolean,
  context: TypeTableContext,
  form: TableForm,
): string {
  const [only] = row.field.groups;
  const documentation =
    row.documentation ??
    // A row without words of its own says what its type is.
    (only?.kind === "named" && row.field.groups.length === 1
      ? context.named(only.name)?.summary
      : undefined) ??
    "";
  const parameters = new Map(
    [...documentation.matchAll(PARAMETER_TAG)].map(([, name, text]) => [
      name ?? "",
      (text ?? "").replace(/\s+/g, " ").trim(),
    ]),
  );
  const text = rowText(documentation.replaceAll(OTHER_TAGS, ""));
  const groups = open_groups(row, level, is_given, parameters, context);
  const has_more = groups.length > 0 || row.extra !== undefined;
  // A short text that nothing follows stands whole in its row.
  const whole = `${text.about} ${text.more}`.trim();
  const fits = !has_more && whole.length <= LONGEST_ROW_TEXT;
  const { about, more } = fits ? { about: whole, more: "" } : text;
  const opens = has_more || more !== "";
  const name = html(row.field.name);
  // A long name breaks between its words.
  const shown = html(row.field.name.replace(/(?<=[a-z0-9])(?=[A-Z])/g, "\u0000")).replaceAll(
    "\u0000",
    "<wbr>",
  );
  // The stylesheet hides a closed row, and shows it where no script could open it.
  const inside = parent === undefined ? "" : ` data-in="${parent}" data-closed`;
  const label = opens
    ? `<button aria-expanded="false" class="api-row__open" type="button">${shown}</button>`
    : `<a href="#${row.id}">${shown}</a>`;
  const search =
    level === 0
      ? ` data-member="${name}" data-pagefind-weight="${row.weight ?? 1}"`
      : " data-pagefind-ignore";
  const is_case = form === "cases" && level === 0;
  // A union's cases have no Default column: a field that can be left out says so.
  const left_out =
    form === "cases" && level > 0 && row.field.isOptional && !is_given
      ? '<span class="tok-say">Can be left out.</span> '
      : "";
  const lines = [
    `<tr class="api-row${is_case ? " api-row--case" : ""}${level === 0 ? " api-member" : ""}" data-level="${level}" data-plain="${html(row.field.plain)}" id="${row.id}"${opens ? " data-opens" : ""}${inside}${search}>`,
    '<td class="api-row__sign"></td>',
    `<th scope="row">${label}</th>`,
    `<td class="api-row__type">${wordsHtml(row.field.words, context)}</td>`,
    ...(form !== "fields"
      ? []
      : [`<td class="api-row__default">${standard_html(row.field, text.standard, is_given)}</td>`]),
    `<td class="api-row__about">${left_out}${context.prose(about)}${row.searchAnchor ?? ""}</td>`,
    "</tr>",
  ];
  const rest = [
    more === "" ? "" : `<p>${context.prose(more)}</p>`,
    row.extra === undefined ? "" : `\n\n${row.extra}\n\n`,
    ...groups.map(({ title }) => (title === "" ? "" : `<p class="api-row__what">${title}</p>`)),
  ].join("");
  if (rest !== "") {
    lines.push(
      `<tr class="api-row-rest" data-in="${row.id}" data-level="${level + 1}" data-closed${level === 0 ? "" : " data-pagefind-ignore"}><td class="api-row__sign"></td><td colspan="${form === "fields" ? 4 : 3}"><div>${rest}</div></td></tr>`,
    );
  }
  for (const group of groups) {
    for (const inner of group.rows) {
      lines.push(row_html(inner, level + 1, row.id, group.isGiven, context, form));
    }
  }
  return lines.join("");
}

const TABLE_COLUMNS = {
  fields: ["Name", "Type", "Default", "What it does"],
  bare: ["Name", "Type", "What it does"],
  cases: ["Name", "Takes", "What it does"],
} as const satisfies Record<TableForm, readonly string[]>;

function table_bodies(
  groups: readonly TypeRowGroup[],
  context: TypeTableContext,
  form: TableForm,
): string {
  return groups
    .map(({ title, id, rows, isGiven: is_given = false }) => {
      const heading =
        title === undefined
          ? ""
          : `<tr class="api-row-group"><td class="api-row__sign"></td><th colspan="${TABLE_COLUMNS[form].length}" scope="rowgroup"><h3 class="api-member-group"${id === undefined ? "" : ` id="${id}"`}>${html(title)}</h3></th></tr>`;
      return `<tbody>${heading}${rows.map((row) => row_html(row, 0, undefined, is_given, context, form)).join("")}</tbody>`;
    })
    .join("");
}

/**
 * The table of a type's rows, as HTML without empty lines, where Markdown
 * would end it; only around a row's own examples, which are Markdown.
 */
export function renderTypeTable(
  label: string,
  groups: readonly TypeRowGroup[],
  context: TypeTableContext,
  form: TypeTableForm = "fields",
): string {
  const rows = (used: TableForm): string => table_bodies(groups, context, used);
  const has_defaults = /class="api-row__default">[^<]*<(?!\/td)/.test(
    form === "fields" ? rows(form) : "",
  );
  const used: TableForm = form === "fields" && !has_defaults ? "bare" : form;
  return [
    `<table aria-label="${html(label)}" class="api-type api-type--${used}">`,
    '<thead><tr><td class="api-row__sign"><button aria-label="Open all rows" class="api-type__all" type="button"></button></td>',
    `${TABLE_COLUMNS[used].map((column) => `<th scope="col">${column}</th>`).join("")}</tr></thead>`,
    rows(used),
    "</table>",
  ].join("");
}
