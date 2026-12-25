/**
 * The short note at the end of a code line while the reader rests on a name:
 * its type in a few characters, and for a property whether it must be there.
 * The whole signature stands in the explanation that a click opens.
 */

/** A type longer than this is told by its number of alternatives. */
const LONGEST_TYPE = 28;
const MOST_FIELDS = 3;
const MOST_LITERALS = 2;

const LITERAL = /^(?:"[^"]*"|'[^']*'|-?\d[\d.]*|true|false|null)$/;
/** `ProtectedRange.label?`: a member as the compiler names it, with its type's name first. */
const OWNED_MEMBER = /^[A-Z][\w$]*(?:<.*>)?\.[\w$]+\??$/;

/** The parts of `text` between `separator`s that stand outside every bracket. */
function top_level_parts(text: string, separator: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let part = "";
  let quote = "";
  for (const [index, character] of [...text].entries()) {
    if (quote !== "") quote = character === quote ? "" : quote;
    else if (character === '"' || character === "'") quote = character;
    else if ("([{<".includes(character)) depth += 1;
    else if (")]}".includes(character) || (character === ">" && text[index - 1] !== "="))
      depth -= 1;
    else if (character === separator && depth === 0) {
      parts.push(part);
      part = "";
      continue;
    }
    part += character;
  }
  parts.push(part);
  return parts.map((each) => each.trim()).filter((each) => each !== "");
}

function short_object(type: string): string {
  const names = top_level_parts(type.slice(1, -1), ";").map(
    (field) => /^(?:readonly )?([\w$]+)/.exec(field)?.[1],
  );
  const is_plain = names.length <= MOST_FIELDS && !names.includes(undefined);
  return is_plain ? `{${names.join(", ")}}` : "object";
}

function short_type(type: string): string {
  const alternatives = top_level_parts(type, "|").filter((each) => each !== "undefined");
  const [only = "undefined"] = alternatives;
  if (alternatives.length > 1) {
    if (alternatives.every((each) => LITERAL.test(each)) && alternatives.length > MOST_LITERALS) {
      return `one of ${alternatives.length} values`;
    }
    const joined = alternatives.map(short_type).join(" | ");
    return joined.length > LONGEST_TYPE ? `one of ${alternatives.length} types` : joined;
  }
  const plain = only.replace(/^readonly /, "");
  if (top_level_parts(plain, "=").length > 1) return "function";
  if (plain.endsWith("[]")) return `${short_type(plain.slice(0, -2))}[]`;
  if (plain.startsWith("(") && plain.endsWith(")")) return short_type(plain.slice(1, -1));
  if (plain.startsWith("{")) return short_object(plain);
  const generic = /^([\w$.]+)<(.*)>$/s.exec(plain);
  if (generic === null) return plain;
  const [, name = "", inner = ""] = generic;
  return name === "Array" || name === "ReadonlyArray" ? `${short_type(inner)}[]` : name;
}

export interface CodeNote {
  /** The type in a few characters; empty when the signature names none. */
  readonly type: string;
  /** For a key: `required`, `optional` or its default. */
  readonly need?: string;
}

/**
 * The note for a name with this signature, as the compiler writes it.
 * `isKey` says that the name is a key the reader writes, not a member they
 * read: only a key can be required, optional or have a default.
 */
export function codeNote(signature: string, isKey: boolean, defaultValue?: string): CodeNote {
  const text = signature.replace(/\s+/g, " ").replace(/ \(\+\d+ overloads?\)$/, "");
  const declared = /^(type|interface|class|enum|namespace|module)\b/.exec(text)?.[1];
  if (declared !== undefined) return { type: declared };

  const [head = ""] = top_level_parts(text, ":");
  const type = text.slice(head.length + 1).trim();
  if (type === "") return { type };
  if (head.endsWith(")")) return { type: `→ ${short_type(type)}` };
  if (!isKey || !OWNED_MEMBER.test(head)) return { type: short_type(type) };
  const need = head.endsWith("?") ? "optional" : "required";
  return {
    type: short_type(type),
    need: defaultValue === undefined ? need : `default ${defaultValue}`,
  };
}
