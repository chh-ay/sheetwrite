/**
 * A sheet written as a Markdown table:
 *
 *   ```sheet label="The Sales sheet" rows=4
 *   | Notebook | 12          |
 *   | Pen      | 4           |
 *   | Total    | =SUM(B1:B2) |
 *   ```
 *
 * The first line is row 1 and the first cell of a line is column A. The page
 * holds it as a table, and `<LiveGrid>` puts an editable grid in its place.
 * What to do with the sheet is the paragraph below it: Markdown takes no
 * backtick in the opening line of a fence.
 */

import type { HastNode } from "./build-hast.js";

/** A cell as the page writes it: a formula, a number or text. */
export type SheetCells = readonly (readonly string[])[];

export interface SheetFence {
  /** The accessible name of the sheet. */
  readonly label: string;
  /** Rows the sheet has, empty ones below the cells included. */
  readonly rows: number;
  readonly cells: SheetCells;
}

/** `| --- | ---: |`, which Markdown editors put below a table's first row; further down it is a row of dashes. */
const RULE_LINE = /^\|(?:\s*:?-+:?\s*\|)+$/;

/** The opening line after its language: `label="…"`, then `rows=…` if the sheet has empty rows. */
const OPENING = /^label="([^"]+)"(?: rows=(\d+))?$/;

/** Reads a `sheet` fence; a malformed one fails the build. */
export function parseSheetFence(meta: string, body: string): SheetFence {
  const [, label, row_count] = OPENING.exec(meta.trim()) ?? [];
  if (label === undefined)
    throw new Error(`A sheet opens with label="…", then rows=… if it needs them, not: ${meta}`);
  const cells: string[][] = [];
  const lines = body
    .split("\n")
    .map((each) => each.trim())
    .filter((line) => line !== "");
  for (const [index, line] of lines.entries()) {
    if (index === 1 && RULE_LINE.test(line)) continue;
    if (!/^\|.*\|$/.test(line)) throw new Error(`Sheet line "${line}" needs a | at both ends`);
    // `\|` is a bar inside a cell.
    cells.push(
      line
        .slice(1, -1)
        .split(/(?<!\\)\|/)
        .map((cell) => cell.trim().replaceAll("\\|", "|")),
    );
  }
  const width = cells[0]?.length;
  if (width === undefined) throw new Error(`The sheet "${label}" has no cells`);
  const uneven = cells.findIndex((row) => row.length !== width);
  if (uneven !== -1)
    throw new Error(`Row ${uneven + 1} of the sheet "${label}" has not ${width} cells`);
  const rows = Number(row_count ?? cells.length);
  if (rows < cells.length) throw new Error(`The sheet "${label}" has more cells than rows=${rows}`);
  return { label, rows, cells };
}

/** The grid's column letters (32) and sheet tabs (36) around its rows, in CSS pixels. */
const SHEET_FRAME_PX = 68;
const SHEET_ROW_PX = 28;

interface FenceNode extends HastNode {
  children?: FenceNode[];
  /** A fence's info string after its language, on its `code` element. */
  data?: { meta?: string | null };
}

/** Rehype plugin: a `sheet` fence becomes the `<LiveGrid>` that shows its cells. */
export function sheetFences() {
  return (tree: FenceNode): void => {
    const visit = (node: FenceNode): void => {
      if (node.children === undefined) return;
      node.children = node.children.map((child) => {
        const code = child.tagName === "pre" ? child.children?.[0] : undefined;
        const language = [code?.properties?.className ?? []].flat().map(String);
        if (code === undefined || !language.includes("language-sheet")) {
          visit(child);
          return child;
        }
        const body = (code.children ?? []).map((text) => text.value ?? "").join("");
        const { label, rows, cells } = parseSheetFence(code.data?.meta ?? "", body);
        const props = {
          label,
          height: SHEET_FRAME_PX + rows * SHEET_ROW_PX,
          rows,
          cells: JSON.stringify(cells),
        };
        return {
          type: "mdxJsxFlowElement",
          name: "LiveGrid",
          attributes: Object.entries(props).map(([name, value]) => ({
            type: "mdxJsxAttribute",
            name,
            value: String(value),
          })),
          children: [],
        };
      });
    };
    visit(tree);
  };
}
