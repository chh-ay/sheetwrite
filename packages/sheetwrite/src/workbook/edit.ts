import type { Style } from "#workbook/types";

/**
 * What an edit writes to one cell. A text that starts with `=` stays a text, and
 * `{ text }` is one that `parseTexts` leaves as it is.
 */
export type CellInput =
  | number
  | string
  | boolean
  | null
  | { readonly text: string }
  | { readonly formula: string }
  | { readonly error: string };

/** A block of cells that goes beside the edits, by its place in their list of blocks. */
export interface CellBlock {
  readonly block: number;
}

interface SortKey {
  /** Such as `B`. */
  readonly column: string;
  /** The entries of `customList` come first, in their order. */
  readonly by: { readonly value: { readonly customList?: readonly string[] } };
  readonly isDescending?: boolean;
}

/** A `target` names its sheet, as in `Data!B2:C5`. */
export type Edit =
  | { readonly action: "enterText"; readonly target: string; readonly text: string }
  | {
      readonly action: "writeCells";
      readonly target: string;
      readonly values: CellInput | readonly (readonly CellInput[])[] | CellBlock;
      /**
       * Reads each string as Excel reads plain text from the clipboard, for the cell where it
       * lands. The values have to be rows or a block. Formulas run only with `runFormulas`.
       * In a block every text is read; only rows can have a `{ text }` that stays as it is.
       */
      readonly parseTexts?: boolean | { readonly runFormulas?: boolean };
    }
  | {
      readonly action: "clearCells";
      readonly target: string;
      readonly parts?: readonly ("content" | "styles")[];
    }
  | { readonly action: "setCellStyle"; readonly target: string; readonly style: Style }
  | {
      readonly action: "insertCells";
      readonly target: string;
      readonly shift?: "down" | "right";
    }
  | {
      readonly action: "deleteCells";
      readonly target: string;
      readonly shift?: "up" | "left";
    }
  | {
      readonly action: "sortRows";
      readonly target: string;
      readonly keys: readonly SortKey[];
      readonly hasHeaderRow?: boolean;
    };
