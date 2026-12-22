import {
  assertResource,
  boundedErrorText,
  checkAbort,
  type XlsxCodecContext,
} from "./resources.js";

const UTF8 = new TextDecoder("utf-8", { fatal: true });
const ENCODER = new TextEncoder();

export interface XmlElement {
  readonly name: string;
  readonly attributes: Readonly<Record<string, string>>;
  readonly children: readonly XmlElement[];
  readonly text: string;
}

interface MutableXmlElement {
  name: string;
  attributes: Record<string, string>;
  children: MutableXmlElement[];
  text: string;
  /**
   * Exact UTF-8 bytes of `text`, or -1 while `text` is too short to pass
   * `maxXmlTextBytes`: UTF-8 takes at most three bytes per UTF-16 unit.
   */
  textBytes: number;
}

function xml_failure(part: string, message: string, cause?: unknown): never {
  throw new TypeError(
    boundedErrorText(`Sheetwrite: invalid XLSX XML in ${part}: ${message}`),
    cause === undefined ? undefined : { cause },
  );
}

function utf8_length(value: string): number {
  let bytes = 0;
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && index + 1 < value.length) {
      const trail = value.charCodeAt(index + 1);
      if (trail >= 0xdc00 && trail <= 0xdfff) {
        bytes += 4;
        index += 1;
      } else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}

/** Append `decoded` to the text of `element`, failing once the text passes `maxXmlTextBytes`. */
function append_element_text(
  element: MutableXmlElement,
  decoded: string,
  context: XlsxCodecContext,
): void {
  element.text += decoded;
  if (element.textBytes >= 0) element.textBytes += utf8_length(decoded);
  else if (element.text.length * 3 > context.limits.maxXmlTextBytes) {
    // Appended pieces never split a surrogate pair, so one count of the
    // whole text equals the sum of the pieces' counts.
    element.textBytes = utf8_length(element.text);
  } else return;
  assertResource(context, "maxXmlTextBytes", element.textBytes);
}

/** An `&` that does not start one of the five predefined entities. */
const OTHER_ENTITY = /&(?!(?:amp|lt|gt|quot|apos);)/;

/**
 * `value` with the five predefined entities decoded, or undefined when it holds any other
 * reference: a character reference, or one `decode_xml_entities` rejects.
 */
export function decodePredefinedEntities(value: string): string | undefined {
  if (!value.includes("&")) return value;
  if (OTHER_ENTITY.test(value)) return undefined;
  // `&amp;` goes last, so the text it frees (`&amp;lt;` → `&lt;`) stays as written.
  return value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&amp;", "&");
}

function decode_xml_entities(value: string, part: string): string {
  const predefined = decodePredefinedEntities(value);
  if (predefined !== undefined) return predefined;
  let output = "";
  let cursor = 0;
  while (cursor < value.length) {
    const ampersand = value.indexOf("&", cursor);
    if (ampersand < 0) {
      output += value.slice(cursor);
      break;
    }
    output += value.slice(cursor, ampersand);
    const semicolon = value.indexOf(";", ampersand + 1);
    if (semicolon < 0) return xml_failure(part, "unterminated entity reference");
    const entity = value.slice(ampersand + 1, semicolon);
    if (entity === "amp") output += "&";
    else if (entity === "lt") output += "<";
    else if (entity === "gt") output += ">";
    else if (entity === "quot") output += '"';
    else if (entity === "apos") output += "'";
    else {
      const numeric = /^#(\d+)$/.exec(entity);
      const hexadecimal = /^#x([\da-f]+)$/i.exec(entity);
      const digits = numeric?.[1] ?? hexadecimal?.[1];
      if (digits === undefined) return xml_failure(part, `unknown entity &${entity};`);
      const code_point = Number.parseInt(digits, numeric ? 10 : 16);
      const valid_xml_character =
        code_point === 0x9 ||
        code_point === 0xa ||
        code_point === 0xd ||
        (code_point >= 0x20 && code_point <= 0xd7ff) ||
        (code_point >= 0xe000 && code_point <= 0xfffd) ||
        (code_point >= 0x10000 && code_point <= 0x10ffff);
      if (!valid_xml_character) {
        return xml_failure(part, `invalid character reference &${entity};`);
      }
      output += String.fromCodePoint(code_point);
    }
    cursor = semicolon + 1;
  }
  return output;
}

/** Characters matched by `/\s/` beyond the ASCII ones checked inline. */
const NON_ASCII_SPACE = /\s/;
const ASCII_SPACE = 0x20;
const ASCII_TAB = 0x09;
const ASCII_CARRIAGE_RETURN = 0x0d;
const ASCII_MAX = 0x7f;
const CODE_QUOTE = 0x22;
const CODE_APOSTROPHE = 0x27;
const CODE_GREATER_THAN = 0x3e;
const CODE_SLASH = 0x2f;
const CODE_EQUALS = 0x3d;

/** Same set as `/\s/.test(char)`; NaN (past the end) is not space. */
function is_xml_space(code: number): boolean {
  if (code === ASCII_SPACE || (code >= ASCII_TAB && code <= ASCII_CARRIAGE_RETURN)) return true;
  return code > ASCII_MAX && NON_ASCII_SPACE.test(String.fromCharCode(code));
}

/**
 * End offset of the name starting at `start`, or `start` when there is none.
 * Same grammar as `XML_NAME`: `[A-Za-z_][A-Za-z0-9_.:-]*`.
 */
function scan_xml_name(source: string, start: number): number {
  const first = source.charCodeAt(start) | 0x20;
  const first_is_letter = first >= 0x61 && first <= 0x7a;
  if (!first_is_letter && source.charCodeAt(start) !== 0x5f) return start;
  let index = start + 1;
  while (index < source.length) {
    const code = source.charCodeAt(index);
    const lower = code | 0x20;
    const is_name_char =
      (lower >= 0x61 && lower <= 0x7a) ||
      (code >= 0x30 && code <= 0x39) ||
      code === 0x5f ||
      code === 0x2e ||
      code === 0x3a ||
      code === 0x2d;
    if (!is_name_char) break;
    index += 1;
  }
  return index;
}

function find_tag_end(xml: string, start: number, part: string): number {
  let quote = 0;
  for (let index = start; index < xml.length; index++) {
    const code = xml.charCodeAt(index);
    if (quote !== 0) {
      if (code === quote) quote = 0;
    } else if (code === CODE_QUOTE || code === CODE_APOSTROPHE) quote = code;
    else if (code === CODE_GREATER_THAN) return index;
  }
  return xml_failure(part, "unterminated tag");
}

function parse_start_tag(
  source: string,
  part: string,
  context: XlsxCodecContext,
): { name: string; attributes: Record<string, string>; selfClosing: boolean } {
  let offset = 0;
  while (is_xml_space(source.charCodeAt(offset))) offset += 1;
  const name_end = scan_xml_name(source, offset);
  if (name_end === offset) return xml_failure(part, "element name is invalid");
  const name = source.slice(offset, name_end);
  offset = name_end;
  const attributes: Record<string, string> = Object.create(null);
  let attribute_count = 0;
  let self_closing = false;
  while (offset < source.length) {
    while (is_xml_space(source.charCodeAt(offset))) offset += 1;
    if (source.charCodeAt(offset) === CODE_SLASH) {
      self_closing = true;
      offset += 1;
      while (is_xml_space(source.charCodeAt(offset))) offset += 1;
      if (offset !== source.length)
        return xml_failure(part, "unexpected content after self-closing slash");
      break;
    }
    if (offset === source.length) break;
    const attribute_end = scan_xml_name(source, offset);
    if (attribute_end === offset) return xml_failure(part, `attribute on ${name} is invalid`);
    const attribute_name = source.slice(offset, attribute_end);
    offset = attribute_end;
    while (is_xml_space(source.charCodeAt(offset))) offset += 1;
    if (source.charCodeAt(offset) !== CODE_EQUALS) {
      return xml_failure(part, `attribute ${attribute_name} has no value`);
    }
    offset += 1;
    while (is_xml_space(source.charCodeAt(offset))) offset += 1;
    const quote = source.charCodeAt(offset);
    if (quote !== CODE_QUOTE && quote !== CODE_APOSTROPHE)
      return xml_failure(part, `attribute ${attribute_name} is unquoted`);
    const end = source.indexOf(quote === CODE_QUOTE ? '"' : "'", offset + 1);
    if (end < 0) return xml_failure(part, `attribute ${attribute_name} is unterminated`);
    if (Object.hasOwn(attributes, attribute_name))
      return xml_failure(part, `attribute ${attribute_name} is duplicated`);
    attribute_count += 1;
    assertResource(context, "maxXmlAttributesPerElement", attribute_count);
    const attribute_value = decode_xml_entities(source.slice(offset + 1, end), part);
    // UTF-8 takes at most three bytes per UTF-16 unit, so a short value needs no count.
    if (attribute_value.length * 3 > context.limits.maxXmlTextBytes) {
      assertResource(context, "maxXmlTextBytes", utf8_length(attribute_value));
    }
    attributes[attribute_name] = attribute_value;
    offset = end + 1;
  }
  return { name, attributes, selfClosing: self_closing };
}

/**
 * XML's line-end handling: a raw CR LF, or a CR alone, is a line feed. Excel
 * writes a line break in a cell as a raw CR LF, and a CR the text holds as
 * `_x000D_`, which this leaves alone, as it does `&#13;`.
 */
function normalize_line_ends(text: string): string {
  return text.includes("\r") ? text.replace(/\r\n?/gu, "\n") : text;
}

/** Parse a bounded XML part without DTDs, custom entities, or network-capable constructs. */
export function parseXml(bytes: Uint8Array, part: string, context: XlsxCodecContext): XmlElement {
  assertResource(context, "maxEntryUncompressedBytes", bytes.byteLength);
  let xml: string;
  try {
    xml = normalize_line_ends(UTF8.decode(bytes));
  } catch (error) {
    if (!(error instanceof TypeError)) throw error;
    return xml_failure(part, "content is not valid UTF-8", error);
  }
  if (/<!DOCTYPE|<!ENTITY/i.test(xml)) return xml_failure(part, "DTDs and entities are forbidden");
  const roots: MutableXmlElement[] = [];
  const stack: MutableXmlElement[] = [];
  let element_count = 0;
  let cursor = 0;
  const append_text = (raw: string, cdata = false): void => {
    if (raw.length === 0) return;
    const current = stack.at(-1);
    const decoded = cdata ? raw : decode_xml_entities(raw, part);
    if (!current) {
      if (decoded.trim().length > 0) xml_failure(part, "text exists outside the root element");
      return;
    }
    append_element_text(current, decoded, context);
  };

  while (cursor < xml.length) {
    if ((element_count & 4_095) === 0) checkAbort(context);
    const open = xml.indexOf("<", cursor);
    if (open < 0) {
      append_text(xml.slice(cursor));
      cursor = xml.length;
      break;
    }
    append_text(xml.slice(cursor, open));
    if (xml.startsWith("<!--", open)) {
      const end = xml.indexOf("-->", open + 4);
      if (end < 0) return xml_failure(part, "comment is unterminated");
      cursor = end + 3;
      continue;
    }
    if (xml.startsWith("<![CDATA[", open)) {
      const end = xml.indexOf("]]>", open + 9);
      if (end < 0) return xml_failure(part, "CDATA is unterminated");
      append_text(xml.slice(open + 9, end), true);
      cursor = end + 3;
      continue;
    }
    if (xml.startsWith("<?", open)) {
      const end = xml.indexOf("?>", open + 2);
      if (end < 0) return xml_failure(part, "processing instruction is unterminated");
      cursor = end + 2;
      continue;
    }
    if (xml.startsWith("</", open)) {
      const end = xml.indexOf(">", open + 2);
      if (end < 0) return xml_failure(part, "closing tag is unterminated");
      const name = xml.slice(open + 2, end).trim();
      const current = stack.pop();
      if (!current || current.name !== name)
        return xml_failure(part, `closing tag ${name} does not match`);
      cursor = end + 1;
      continue;
    }
    if (xml.startsWith("<!", open)) return xml_failure(part, "unsupported declaration");
    const end = find_tag_end(xml, open + 1, part);
    const parsed = parse_start_tag(xml.slice(open + 1, end), part, context);
    element_count += 1;
    assertResource(context, "maxXmlElements", element_count);
    const element: MutableXmlElement = {
      name: parsed.name,
      attributes: parsed.attributes,
      children: [],
      text: "",
      textBytes: -1,
    };
    const siblings = stack.at(-1)?.children ?? roots;
    siblings.push(element);

    if (!parsed.selfClosing) {
      stack.push(element);
      assertResource(context, "maxXmlDepth", stack.length);
    }

    cursor = end + 1;
  }
  const unclosed = stack.at(-1);
  if (unclosed) return xml_failure(part, `element ${unclosed.name} is unclosed`);
  const root = roots[0];
  if (roots.length !== 1 || root === undefined) {
    return xml_failure(part, `expected one root element, found ${roots.length}`);
  }
  return root;
}

export function xmlLocalName(name: string): string {
  const colon = name.indexOf(":");
  return colon < 0 ? name : name.slice(colon + 1);
}

export function xmlChildren(element: XmlElement, localName: string): readonly XmlElement[] {
  return element.children.filter((child) => xmlLocalName(child.name) === localName);
}

export function xmlChild(element: XmlElement, localName: string): XmlElement | undefined {
  return element.children.find((child) => xmlLocalName(child.name) === localName);
}

/** Elements below `element` with local name `localName`, in document order. */
export function* xmlDescendants(element: XmlElement, localName: string): Generator<XmlElement> {
  for (const child of element.children) {
    if (xmlLocalName(child.name) === localName) yield child;
    yield* xmlDescendants(child, localName);
  }
}

/**
 * `element` with the attributes `edit` returns set on each element of its
 * tree. Untouched subtrees are shared, and `element` itself comes back when
 * nothing changes.
 */
export function withXmlAttributes(
  element: XmlElement,
  edit: (element: XmlElement) => Readonly<Record<string, string>> | undefined,
): XmlElement {
  const children = element.children.map((child) => withXmlAttributes(child, edit));
  const set = edit(element);
  const changed =
    set !== undefined &&
    Object.entries(set).some(([name, value]) => element.attributes[name] !== value);
  if (!changed && children.every((child, index) => child === element.children[index]))
    return element;
  return {
    ...element,
    attributes: changed ? { ...element.attributes, ...set } : element.attributes,
    children,
  };
}

export function xmlAttribute(element: XmlElement, localName: string): string | undefined {
  // Same first-match order as walking the attribute entries, but without
  // allocating an entry array or slicing each name: cell attributes are read
  // several times per cell.
  for (const name in element.attributes) {
    const colon = name.indexOf(":");
    const matches =
      colon < 0
        ? name === localName
        : name.length - colon - 1 === localName.length && name.startsWith(localName, colon + 1);
    if (matches) return element.attributes[name];
  }
  return undefined;
}

export function xmlBoolean(value: string | undefined): boolean {
  return value === "1" || value?.toLowerCase() === "true";
}

/** Decode SpreadsheetML's UTF-16 `_xHHHH_` string escapes. */
export function decodeXstring(value: string): string {
  if (!/_x[\da-f]{4}_/i.test(value)) return value;
  let output = "";
  for (let index = 0; index < value.length;) {
    const literal_escape = /^_x005F_(x[\da-f]{4}_)/i.exec(value.slice(index));
    const literal = literal_escape?.[1];
    if (literal_escape && literal !== undefined) {
      output += `_${literal}`;
      index += literal_escape[0].length;
      continue;
    }
    const encoded = /^_x([\da-f]{4})_/i.exec(value.slice(index));
    const code = encoded?.[1];
    if (encoded && code !== undefined) {
      output += String.fromCharCode(Number.parseInt(code, 16));
      index += encoded[0].length;
      continue;
    }
    output += value.charAt(index);
    index += 1;
  }
  return output;
}

/** The rest of a literal `_xHHHH_` after its `_`, which ST_Xstring would decode. */
const XSTRING_ESCAPE_TAIL = /x[\da-f]{4}_/iy;

/**
 * A UTF-16 unit XML cannot hold; a surrogate here is one without its pair.
 * A carriage return counts: XML reads a raw one as a line feed, so Excel
 * would not see it.
 */
function forbidden_xml_unit(code: number): boolean {
  return (
    code <= 0x8 ||
    (code >= 0xb && code <= 0x1f) ||
    (code >= 0xd800 && code <= 0xdfff) ||
    code === 0xfffe ||
    code === 0xffff
  );
}

/**
 * Encode XML-forbidden UTF-16 units and literal escape-looking text as ST_Xstring.
 * Text that needs no encoding is returned unchanged.
 */
export function encodeXstring(value: string): string {
  let output = "";
  let copied = 0;
  for (let index = 0; index < value.length; index++) {
    const code = value.charCodeAt(index);
    let encoded: string;
    if (code === 0x5f) {
      XSTRING_ESCAPE_TAIL.lastIndex = index + 1;
      if (!XSTRING_ESCAPE_TAIL.test(value)) continue;
      encoded = "_x005F_";
    } else if (code >= 0xd800 && code <= 0xdbff && is_low_surrogate(value.charCodeAt(index + 1))) {
      index += 1;
      continue;
    } else if (forbidden_xml_unit(code)) {
      encoded = `_x${code.toString(16).toUpperCase().padStart(4, "0")}_`;
    } else {
      continue;
    }
    output += value.slice(copied, index) + encoded;
    copied = index + 1;
  }
  return copied === 0 ? value : output + value.slice(copied);
}

function is_low_surrogate(code: number): boolean {
  return code >= 0xdc00 && code <= 0xdfff;
}

/** True when the element is the expected OOXML root in an allowed namespace. */
export function xmlRootMatches(
  root: XmlElement,
  localName: string,
  namespaces: readonly string[],
): boolean {
  const colon = root.name.indexOf(":");
  const namespace =
    colon < 0 ? root.attributes.xmlns : root.attributes[`xmlns:${root.name.slice(0, colon)}`];
  return (
    xmlLocalName(root.name) === localName &&
    namespace !== undefined &&
    namespaces.includes(namespace)
  );
}

/** Require an expected OOXML root and one allowed Strict/Transitional namespace. */
export function assertXmlRoot(
  root: XmlElement,
  localName: string,
  namespaces: readonly string[],
  part: string,
): void {
  if (!xmlRootMatches(root, localName, namespaces)) {
    xml_failure(part, `expected ${localName} in an allowed OOXML namespace`);
  }
}

/** The entity for a character XML text and attributes must escape, if any. */
function xml_escape(code: number): string | undefined {
  if (code === 0x26) return "&amp;";
  if (code === 0x3c) return "&lt;";
  if (code === 0x3e) return "&gt;";
  if (code === 0x22) return "&quot;";
  if (code === 0x27) return "&apos;";
  return undefined;
}

/** Escape `&<>"'` for XML text and attributes; text without them is returned unchanged. */
export function escapeXml(value: string): string {
  let output = "";
  let copied = 0;
  for (let index = 0; index < value.length; index++) {
    const entity = xml_escape(value.charCodeAt(index));
    if (entity === undefined) continue;
    output += value.slice(copied, index) + entity;
    copied = index + 1;
  }
  return copied === 0 ? value : output + value.slice(copied);
}

/**
 * `value` as the text of an ST_Xstring attribute. XML reads a raw tab or line
 * break in an attribute as a space, so Excel escapes them there.
 */
export function xstringAttribute(value: string): string {
  return escapeXml(encodeXstring(value)).replace(/[\t\n]/gu, (character) =>
    character === "\n" ? "_x000A_" : "_x0009_",
  );
}

const XML_OUTPUT_CHUNK_BYTES = 64 * 1024;

/** Incrementally bounds generated XML before joining and UTF-8 encoding it. */
export class XmlBuffer {
  readonly #parts: string[] = [];
  #bytes = 0;
  #pending_bytes = 0;

  constructor(private readonly context: XlsxCodecContext) {}

  append(value: string): void {
    const bytes = utf8_length(value);
    this.#bytes += bytes;
    assertResource(this.context, "maxEntryUncompressedBytes", this.#bytes);
    this.#pending_bytes += bytes;
    this.#parts.push(value);
  }

  appendText(value: string): void {
    const encoded = escapeXml(encodeXstring(value));
    assertResource(this.context, "maxXmlTextBytes", utf8_length(encoded));
    this.append(encoded);
  }

  /** Release completed writer fragments without retaining the full XML part. */
  drain(force = false): readonly Uint8Array[] | undefined {
    if (!force && this.#pending_bytes < XML_OUTPUT_CHUNK_BYTES) return;

    const encoded = ENCODER.encode(this.#parts.join(""));
    this.#parts.length = 0;
    this.#pending_bytes = 0;
    const chunks: Uint8Array[] = [];
    for (let offset = 0; offset < encoded.length; offset += XML_OUTPUT_CHUNK_BYTES) {
      chunks.push(encoded.subarray(offset, offset + XML_OUTPUT_CHUNK_BYTES));
    }
    return chunks;
  }

  finish(): Uint8Array {
    return ENCODER.encode(this.text());
  }

  text(): string {
    checkAbort(this.context);
    return this.#parts.join("");
  }
}
