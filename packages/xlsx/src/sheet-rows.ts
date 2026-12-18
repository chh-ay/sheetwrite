import type { XlsxResourceLimits } from "@sheetwrite/core";

import {
  decodePredefinedEntities,
  scanXmlName,
  type XmlChildScan,
  type XmlElement,
  type XmlScanBudget,
  xmlAttribute,
  xmlChild,
  xmlChildren,
} from "./xml.js";

/** The attributes the reader uses of one worksheet `<row>`, and its `<c>` cells. */
export interface SheetRow {
  readonly r: string | undefined;
  readonly s: string | undefined;
  readonly ht: string | undefined;
  readonly customHeight: string | undefined;
  readonly customFormat: string | undefined;
  readonly hidden: string | undefined;
  readonly outlineLevel: string | undefined;
  readonly collapsed: string | undefined;
  readonly cells: readonly SheetCell[];
}

/** The attributes and content the reader uses of one `<c>`. */
export interface SheetCell {
  readonly r: string | undefined;
  readonly s: string | undefined;
  readonly t: string | undefined;
  readonly cm: string | undefined;
  /** The value metadata block of a rich value, such as Excel's `#SPILL!` error. */
  readonly vm: string | undefined;
  /** The text of the first `<v>`, or "" without one. */
  readonly value: string;
  /** The first `<f>`. */
  readonly formula: SheetFormula | undefined;
  /** The element an inline string reads its text from: the first `<is>`, else the cell. */
  readonly inline: XmlElement | undefined;
}

export interface SheetFormula {
  readonly text: string;
  readonly t: string | undefined;
  readonly ref: string | undefined;
  readonly si: string | undefined;
  /** `1` when Excel calculates the formula always: volatile, circular, or reading one. */
  readonly ca: string | undefined;
}

/** A `<row>` the scanner read, and where it ended. */
export interface ScannedSheetRow extends XmlChildScan {
  readonly row: SheetRow;
}

/** A row the tree parser built, as the scanner reads it. */
export function sheetRowFromElement(row: XmlElement): SheetRow {
  return {
    r: xmlAttribute(row, "r"),
    s: xmlAttribute(row, "s"),
    ht: xmlAttribute(row, "ht"),
    customHeight: xmlAttribute(row, "customHeight"),
    customFormat: xmlAttribute(row, "customFormat"),
    hidden: xmlAttribute(row, "hidden"),
    outlineLevel: xmlAttribute(row, "outlineLevel"),
    collapsed: xmlAttribute(row, "collapsed"),
    cells: xmlChildren(row, "c").map((cell): SheetCell => {
      const formula = xmlChild(cell, "f");
      return {
        r: xmlAttribute(cell, "r"),
        s: xmlAttribute(cell, "s"),
        t: xmlAttribute(cell, "t"),
        cm: xmlAttribute(cell, "cm"),
        vm: xmlAttribute(cell, "vm"),
        value: xmlChild(cell, "v")?.text ?? "",
        formula: formula && {
          text: formula.text,
          t: xmlAttribute(formula, "t"),
          ref: xmlAttribute(formula, "ref"),
          si: xmlAttribute(formula, "si"),
          ca: xmlAttribute(formula, "ca"),
        },
        inline: xmlChild(cell, "is") ?? cell,
      };
    }),
  };
}

const CODE_LESS_THAN = 0x3c;
const CODE_GREATER_THAN = 0x3e;
const CODE_SLASH = 0x2f;
const CODE_EQUALS = 0x3d;
const CODE_QUOTE = 0x22;
const CODE_APOSTROPHE = 0x27;
const CODE_COLON = 0x3a;
const CODE_SPACE = 0x20;
const CODE_TAB = 0x09;
const CODE_CARRIAGE_RETURN = 0x0d;

/** What a start tag turned out to be. */
const BAIL = 0;
const OPEN = 1;
const SELF_CLOSING = 2;
type StartTag = typeof BAIL | typeof OPEN | typeof SELF_CLOSING;

/** The elements whose attributes the reader uses; `OTHER` attributes are only checked. */
const ROW = 0;
const CELL = 1;
const FORMULA = 2;
const OTHER = 3;
type ElementKind = typeof ROW | typeof CELL | typeof FORMULA | typeof OTHER;

const NO_ATTRIBUTES: Readonly<Record<string, string>> = Object.freeze(Object.create(null));
/** UTF-8 takes at most three bytes per UTF-16 unit, as the tree parser's text checks assume. */
const MAX_UTF8_BYTES_PER_UNIT = 3;

/** Whitespace that `parseXml` skips in tags, limited to ASCII; other text makes the scanner bail. */
function is_ascii_space(code: number): boolean {
  return code === CODE_SPACE || (code >= CODE_TAB && code <= CODE_CARRIAGE_RETURN);
}

/**
 * Reads the `<row>` elements of a streamed `sheetData` straight from the decoded worksheet text,
 * without building elements or attribute records. It reads only the shape Excel and other
 * writers use: unprefixed `row`, `c`, `v`, `f`, `is` and `t` elements, ASCII whitespace between
 * them, and text whose only references are the five predefined entities. Anything else, and
 * anything near a resource limit, returns undefined, and the tree parser reads that row; so the
 * tree parser still raises every XML error and limit, with the same message.
 */
export class SheetRowScanner {
  readonly #max_depth: number;
  readonly #max_attributes: number;
  readonly #max_text_units: number;
  #source = "";
  #at = 0;
  #elements = 0;
  #element_budget = 0;
  /** Start and end offsets of each attribute name of the element being read. */
  readonly #names: number[] = [];
  #row_r: string | undefined;
  #row_s: string | undefined;
  #row_ht: string | undefined;
  #row_custom_height: string | undefined;
  #row_custom_format: string | undefined;
  #row_hidden: string | undefined;
  #row_outline_level: string | undefined;
  #row_collapsed: string | undefined;
  #cell_r: string | undefined;
  #cell_s: string | undefined;
  #cell_t: string | undefined;
  #cell_cm: string | undefined;
  #cell_vm: string | undefined;
  #formula_t: string | undefined;
  #formula_ref: string | undefined;
  #formula_si: string | undefined;
  #formula_ca: string | undefined;

  constructor(limits: Readonly<XlsxResourceLimits>) {
    this.#max_depth = limits.maxXmlDepth;
    this.#max_attributes = limits.maxXmlAttributesPerElement;
    this.#max_text_units = Math.floor(limits.maxXmlTextBytes / MAX_UTF8_BYTES_PER_UNIT);
  }

  /** The `<row>` whose `<` is at `start`, or undefined when the tree parser must read it. */
  scan(source: string, start: number, budget: XmlScanBudget): ScannedSheetRow | undefined {
    this.#source = source;
    this.#at = start;
    this.#elements = 0;
    this.#element_budget = budget.elements;
    if (!this.#open("row")) return undefined;
    const tag = this.#attributes(ROW);
    if (tag === BAIL) return undefined;

    const cells: SheetCell[] = [];
    if (tag === OPEN) {
      if (budget.depth > this.#max_depth) return undefined;
      let text_units = 0;
      for (;;) {
        const spaces = this.#spaces();
        text_units += spaces;
        if (spaces < 0 || text_units > this.#max_text_units) return undefined;
        if (source.startsWith("</row>", this.#at)) {
          this.#at += "</row>".length;
          break;
        }
        if (!this.#open("c")) return undefined;
        const cell = this.#cell(budget.depth + 1);
        if (cell === undefined) return undefined;
        cells.push(cell);
      }
    }
    // Only the row's own start tag sets the row fields, so they still hold its attributes.
    const row: SheetRow = {
      r: this.#row_r,
      s: this.#row_s,
      ht: this.#row_ht,
      customHeight: this.#row_custom_height,
      customFormat: this.#row_custom_format,
      hidden: this.#row_hidden,
      outlineLevel: this.#row_outline_level,
      collapsed: this.#row_collapsed,
      cells,
    };
    return { row, end: this.#at, elements: this.#elements };
  }

  /** The cell whose start tag's name was read; it opens at `depth`. */
  #cell(depth: number): SheetCell | undefined {
    const tag = this.#attributes(CELL);
    if (tag === BAIL) return undefined;
    const r = this.#cell_r;
    const s = this.#cell_s;
    const t = this.#cell_t;
    const cm = this.#cell_cm;
    const vm = this.#cell_vm;
    let value: string | undefined;
    let formula: SheetFormula | undefined;
    let inline: XmlElement | undefined;

    if (tag === OPEN) {
      if (depth > this.#max_depth) return undefined;
      let text_units = 0;
      for (;;) {
        const spaces = this.#spaces();
        text_units += spaces;
        if (spaces < 0 || text_units > this.#max_text_units) return undefined;
        if (this.#source.startsWith("</c>", this.#at)) {
          this.#at += "</c>".length;
          break;
        }
        if (value === undefined && this.#open("v")) {
          value = this.#text_element(OTHER, "</v>", depth + 1);
          if (value === undefined) return undefined;
        } else if (formula === undefined && this.#open("f")) {
          formula = this.#formula(depth + 1);
          if (formula === undefined) return undefined;
        } else if (inline === undefined && this.#open("is")) {
          inline = this.#inline(depth + 1);
          if (inline === undefined) return undefined;
        } else return undefined;
      }
    }
    return { r, s, t, cm, vm, value: value ?? "", formula, inline };
  }

  #formula(depth: number): SheetFormula | undefined {
    const text = this.#text_element(FORMULA, "</f>", depth);
    if (text === undefined) return undefined;
    return {
      text,
      t: this.#formula_t,
      ref: this.#formula_ref,
      si: this.#formula_si,
      ca: this.#formula_ca,
    };
  }

  /** An `<is>` holding at most one `<t>`: the elements `displayText` reads of it. */
  #inline(depth: number): XmlElement | undefined {
    const tag = this.#attributes(OTHER);
    if (tag === BAIL) return undefined;
    let text: XmlElement | undefined;

    if (tag === OPEN) {
      if (depth > this.#max_depth) return undefined;
      let text_units = 0;
      for (;;) {
        const spaces = this.#spaces();
        text_units += spaces;
        if (spaces < 0 || text_units > this.#max_text_units) return undefined;
        if (this.#source.startsWith("</is>", this.#at)) {
          this.#at += "</is>".length;
          break;
        }
        if (text !== undefined || !this.#open("t")) return undefined;
        const content = this.#text_element(OTHER, "</t>", depth + 1);
        if (content === undefined) return undefined;
        text = { name: "t", attributes: NO_ATTRIBUTES, children: [], text: content };
      }
    }
    return { name: "is", attributes: NO_ATTRIBUTES, children: text ? [text] : [], text: "" };
  }

  /**
   * The text of an element holding only text, whose start tag's name was read: "" when it is
   * self-closing, else everything up to `closing`, its end tag.
   */
  #text_element(kind: ElementKind, closing: string, depth: number): string | undefined {
    const tag = this.#attributes(kind);
    if (tag !== OPEN) return tag === SELF_CLOSING ? "" : undefined;
    if (depth > this.#max_depth) return undefined;
    const source = this.#source;
    const end = source.indexOf("<", this.#at);
    if (end < 0 || !source.startsWith(closing, end)) return undefined;
    const text = decodePredefinedEntities(source.slice(this.#at, end));
    if (text === undefined || text.length > this.#max_text_units) return undefined;
    this.#at = end + closing.length;
    return text;
  }

  /**
   * Reads `<` and `name` when the element there is `name`, and counts it. False leaves the
   * position as it was.
   */
  #open(name: string): boolean {
    const source = this.#source;
    const at = this.#at;
    if (source.charCodeAt(at) !== CODE_LESS_THAN || !source.startsWith(name, at + 1)) return false;
    const after = source.charCodeAt(at + 1 + name.length);
    if (!is_ascii_space(after) && after !== CODE_GREATER_THAN && after !== CODE_SLASH) return false;
    this.#elements += 1;
    if (this.#elements > this.#element_budget) return false;
    this.#at = at + 1 + name.length;
    return true;
  }

  /** Skips ASCII whitespace up to the next `<`: how many units, or -1 for any other text. */
  #spaces(): number {
    const source = this.#source;
    const start = this.#at;
    let at = start;
    while (is_ascii_space(source.charCodeAt(at))) at += 1;
    if (source.charCodeAt(at) !== CODE_LESS_THAN) return -1;
    this.#at = at;
    return at - start;
  }

  /** Reads the rest of a start tag and keeps the attributes the reader uses of `kind`. */
  #attributes(kind: ElementKind): StartTag {
    const source = this.#source;
    const names = this.#names;
    names.length = 0;
    this.#clear(kind);
    let at = this.#at;

    for (;;) {
      while (is_ascii_space(source.charCodeAt(at))) at += 1;
      const code = source.charCodeAt(at);
      if (code === CODE_GREATER_THAN) {
        this.#at = at + 1;
        return OPEN;
      }
      if (code === CODE_SLASH) {
        at += 1;
        while (is_ascii_space(source.charCodeAt(at))) at += 1;
        if (source.charCodeAt(at) !== CODE_GREATER_THAN) return BAIL;
        this.#at = at + 1;
        return SELF_CLOSING;
      }

      const name_start = at;
      const name_end = scanXmlName(source, at);
      if (name_end === name_start) return BAIL;
      at = name_end;
      while (is_ascii_space(source.charCodeAt(at))) at += 1;
      if (source.charCodeAt(at) !== CODE_EQUALS) return BAIL;
      at += 1;
      while (is_ascii_space(source.charCodeAt(at))) at += 1;
      const quote = source.charCodeAt(at);
      if (quote !== CODE_QUOTE && quote !== CODE_APOSTROPHE) return BAIL;
      const value_end = source.indexOf(quote === CODE_QUOTE ? '"' : "'", at + 1);
      if (value_end < 0) return BAIL;
      if (names.length / 2 >= this.#max_attributes) return BAIL;
      for (let index = 0; index < names.length; index += 2) {
        if (same_text(source, names[index]!, names[index + 1]!, name_start, name_end)) return BAIL;
      }
      names.push(name_start, name_end);
      const value = decodePredefinedEntities(source.slice(at + 1, value_end));
      if (value === undefined || value.length > this.#max_text_units) return BAIL;
      if (kind !== OTHER) this.#keep(kind, name_start, name_end, value);
      at = value_end + 1;
    }
  }

  #clear(kind: ElementKind): void {
    if (kind === ROW) {
      this.#row_r = undefined;
      this.#row_s = undefined;
      this.#row_ht = undefined;
      this.#row_custom_height = undefined;
      this.#row_custom_format = undefined;
      this.#row_hidden = undefined;
      this.#row_outline_level = undefined;
      this.#row_collapsed = undefined;
    } else if (kind === CELL) {
      this.#cell_r = undefined;
      this.#cell_s = undefined;
      this.#cell_t = undefined;
      this.#cell_cm = undefined;
      this.#cell_vm = undefined;
    } else if (kind === FORMULA) {
      this.#formula_t = undefined;
      this.#formula_ref = undefined;
      this.#formula_si = undefined;
      this.#formula_ca = undefined;
    }
  }

  /**
   * Keeps `value` when the attribute's local name is one the reader uses of `kind` and no earlier
   * attribute had that local name, the attribute `xmlAttribute` returns.
   */
  #keep(kind: ElementKind, name_start: number, name_end: number, value: string): void {
    const source = this.#source;
    let local = name_start;
    for (let at = name_start; at < name_end; at++) {
      if (source.charCodeAt(at) === CODE_COLON) {
        local = at + 1;
        break;
      }
    }
    const length = name_end - local;

    if (kind === CELL) {
      if (is_name(source, local, length, "r")) this.#cell_r ??= value;
      else if (is_name(source, local, length, "s")) this.#cell_s ??= value;
      else if (is_name(source, local, length, "t")) this.#cell_t ??= value;
      else if (is_name(source, local, length, "cm")) this.#cell_cm ??= value;
      else if (is_name(source, local, length, "vm")) this.#cell_vm ??= value;
    } else if (kind === FORMULA) {
      if (is_name(source, local, length, "t")) this.#formula_t ??= value;
      else if (is_name(source, local, length, "ref")) this.#formula_ref ??= value;
      else if (is_name(source, local, length, "si")) this.#formula_si ??= value;
      else if (is_name(source, local, length, "ca")) this.#formula_ca ??= value;
    } else if (is_name(source, local, length, "r")) this.#row_r ??= value;
    else if (is_name(source, local, length, "s")) this.#row_s ??= value;
    else if (is_name(source, local, length, "ht")) this.#row_ht ??= value;
    else if (is_name(source, local, length, "customHeight")) this.#row_custom_height ??= value;
    else if (is_name(source, local, length, "customFormat")) this.#row_custom_format ??= value;
    else if (is_name(source, local, length, "hidden")) this.#row_hidden ??= value;
    else if (is_name(source, local, length, "outlineLevel")) this.#row_outline_level ??= value;
    else if (is_name(source, local, length, "collapsed")) this.#row_collapsed ??= value;
  }
}

/** Whether `source` holds the same text from `left` to `left_end` as from `right` to `right_end`. */
function same_text(
  source: string,
  left: number,
  left_end: number,
  right: number,
  right_end: number,
): boolean {
  if (left_end - left !== right_end - right) return false;
  for (let offset = 0; offset < left_end - left; offset++) {
    if (source.charCodeAt(left + offset) !== source.charCodeAt(right + offset)) return false;
  }
  return true;
}

/** Whether the `length` units of `source` from `start` are `name`. */
function is_name(source: string, start: number, length: number, name: string): boolean {
  return length === name.length && source.startsWith(name, start);
}
