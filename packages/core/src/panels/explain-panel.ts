// Formulas › Explain Formula: a side panel that describes the formula in the
// focus cell in fixed text from function metadata, with each reference in the
// colour formula help gives it. It does not calculate, so it never runs a
// volatile or host function. The panel follows the cell selection.

import { colToA1 } from "../a1.js";
import { h } from "../dom.js";
import { analyzeFormula, argumentOf, type FormulaAnalysis } from "../formula-analysis.js";
import { referenceColor } from "../formula-colors.js";
import type { FormulaReference } from "../formula-references.js";
import { storeFunctions } from "../functions/function-list.js";
import { signature } from "../functions/signature.js";
import type { FormulaFunctionMetadata } from "../functions/types.js";
import { selectionCell } from "../selection.js";
import type { Grid, GridPanel } from "../types/grid.js";
import { panelSection, rebuildPanel } from "./panel-dom.js";

const NO_FORMULA = "Select a cell with a formula to explain it.";

function list_of(items: readonly HTMLElement[]): HTMLElement {
  return h("ul", "sheetwrite-explain-list", ...items);
}

function coloured(text: string, reference: FormulaReference): HTMLElement {
  const span = h("span", "sheetwrite-explain-reference", text);
  span.style.color = referenceColor(reference);
  return span;
}

/** The formula text with each reference in its colour. */
function formula_line(text: string, references: readonly FormulaReference[]): HTMLElement {
  const code = h("code", "sheetwrite-explain-formula");

  let at = 0;
  for (const reference of references) {
    code.append(text.slice(at, reference.from));
    code.append(coloured(text.slice(reference.from, reference.to), reference));
    at = reference.to;
  }
  code.append(text.slice(at));

  return code;
}

/** The text of each argument of the call whose name token is `name_index`. */
function call_arguments(text: string, analysis: FormulaAnalysis, name_index: number): string[] {
  const args: string[] = [];
  let depth = 0;
  let start = -1;
  for (const token of analysis.tokens.slice(name_index + 1)) {
    const char = text.charAt(token.from);
    if (token.kind === "paren" && (char === "(" || char === "{")) {
      depth += 1;
      if (depth === 1) start = token.to;
    } else if (token.kind === "paren") {
      depth -= 1;
      if (depth === 0) {
        args.push(text.slice(start, token.from).trim());
        return args.length === 1 && args[0] === "" ? [] : args;
      }
    } else if (depth === 1 && char === ",") {
      args.push(text.slice(start, token.from).trim());
      start = token.to;
    }
  }

  // A call without its `)` takes the rest of the text.
  if (start >= 0) args.push(text.slice(start).trim());
  return args;
}

/**
 * One entry per function call, in the order the calls start. A name without
 * metadata (a LET or LAMBDA name, or any name before the list loads) shows
 * alone; the Problems section reports names the formula cannot call.
 */
function function_items(
  text: string,
  analysis: FormulaAnalysis,
  functions: ReadonlyMap<string, FormulaFunctionMetadata>,
): HTMLElement[] {
  return analysis.tokens.flatMap((token, index) => {
    if (token.kind !== "function") return [];

    const name = text.slice(token.from, token.to).toUpperCase();
    const fn = functions.get(name);
    if (fn === undefined) return [h("li", null, h("strong", null, name))];

    const args = call_arguments(text, analysis, index).map((argument, position) =>
      h(
        "li",
        null,
        h("strong", null, argumentOf(fn, position)?.name ?? `argument ${position + 1}`),
        `: ${argument}`,
      ),
    );
    const item = h("li", null, h("strong", null, signature(fn)), `: ${fn.description}`);
    if (args.length > 0) item.append(list_of(args));
    return [item];
  });
}

function cell_word(count: number): string {
  return count === 1 ? "1 cell" : `${count} cells`;
}

/** One entry per distinct reference: its text, its sheet and its size. */
function reference_items(text: string, references: readonly FormulaReference[]): HTMLElement[] {
  const seen = new Set<number>();
  return references.flatMap((reference) => {
    if (seen.has(reference.colorIndex)) return [];
    seen.add(reference.colorIndex);

    const rows = reference.end.row - reference.start.row + 1;
    const columns = reference.end.col - reference.start.col + 1;
    const where = reference.sheet === null ? "this sheet" : `sheet ${reference.sheet}`;
    const label = coloured(text.slice(reference.from, reference.to), reference);
    return [h("li", null, label, `: ${cell_word(rows * columns)} on ${where}`)];
  });
}

function build_explanation(
  body: HTMLElement,
  grid: Grid,
  functions: readonly FormulaFunctionMetadata[],
): void {
  const focus = selectionCell(grid.getSelection());
  const input = focus === null ? null : grid.getCellInput(focus.row, focus.col);
  const text = input?.text ?? "";
  if (input === null || !text.startsWith("=")) {
    body.append(h("p", "sheetwrite-explain-text", NO_FORMULA));
    return;
  }

  const analysis = analyzeFormula(text, text.length, functions);
  const by_name = new Map(functions.map((fn) => [fn.name.toUpperCase(), fn]));
  const cell = `${colToA1(input.address.col)}${input.address.row + 1}`;

  const formula = panelSection(`Formula in ${cell}`);
  formula.append(formula_line(text, analysis.references));
  body.append(formula);

  const calls = function_items(text, analysis, by_name);
  if (calls.length > 0) {
    const section = panelSection("Functions");
    section.append(list_of(calls));
    body.append(section);
  }

  const references = reference_items(text, analysis.references);
  if (references.length > 0) {
    const section = panelSection("References");
    section.append(list_of(references));
    body.append(section);
  }

  if (analysis.diagnostics.length > 0) {
    const section = panelSection("Problems");
    section.append(list_of(analysis.diagnostics.map((entry) => h("li", null, entry.message))));
    body.append(section);
  }
}

/** The Explain Formula panel; it reads the function list once when it opens. */
export function explainPanel(grid: Grid): GridPanel {
  return {
    title: "Explain Formula",
    render: (body) => {
      let functions: readonly FormulaFunctionMetadata[] = [];
      let is_disposed = false;
      const draw = (): void =>
        rebuildPanel(body, (target) => build_explanation(target, grid, functions));

      draw();
      storeFunctions(grid.store).then(
        (loaded) => {
          if (is_disposed) return;
          functions = loaded;
          draw();
        },
        (error: unknown) => {
          // The panel still shows the formula, its references and syntax errors.
          console.warn("Sheetwrite: Explain Formula could not read the function list", error);
        },
      );

      const unsubscribes = [
        grid.on("selection", draw),
        grid.on("change", draw),
        grid.on("active-sheet", draw),
      ];
      return () => {
        is_disposed = true;
        for (const unsubscribe of unsubscribes) unsubscribe();
      };
    },
  };
}
