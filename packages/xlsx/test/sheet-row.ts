import { type XmlElement, xmlAttribute, xmlChild, xmlChildren } from "../src/xml.js";

/** What the rules of a written file look at in one `<c>`. */
export interface SheetCell {
  readonly r: string | undefined;
  readonly s: string | undefined;
  readonly t: string | undefined;
  readonly cm: string | undefined;
  readonly vm: string | undefined;
  /** The text of `<v>`, or "" without one. */
  readonly value: string;
}

export function sheetRowFromElement(row: XmlElement): {
  readonly r: string | undefined;
  readonly cells: readonly SheetCell[];
} {
  return {
    r: xmlAttribute(row, "r"),
    cells: xmlChildren(row, "c").map((cell) => ({
      r: xmlAttribute(cell, "r"),
      s: xmlAttribute(cell, "s"),
      t: xmlAttribute(cell, "t"),
      cm: xmlAttribute(cell, "cm"),
      vm: xmlAttribute(cell, "vm"),
      value: xmlChild(cell, "v")?.text ?? "",
    })),
  };
}
