import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { externalSheetText, rewriteExternalSheets } from "./external-link-formula.js";
import { connectExternalLinkResolver, type ExternalLinkResolver } from "./external-link-session.js";
import { storeEngine } from "./store/engine-registry.js";
import type { SheetwriteAddon } from "./types/addon.js";
import type { CellAddress } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { ExternalLink, ExternalLinkSheet } from "./types/external-link.js";
import type { Grid } from "./types/grid.js";

export type { ExternalLinkRequest, ExternalLinkResolver } from "./external-link-session.js";
export {
  type ExternalSheetName,
  externalSheetText,
  formulaCallsExternalData,
  formulaContainsExternalReference,
  rewriteExternalSheets,
} from "./external-link-formula.js";

/** The result of updating one link. */
export interface ExternalLinkUpdate {
  /** The linked workbook's name, as the link stores it. */
  readonly book: string;
  /**
   * `updated`: the link has the new values. `unavailable`: the resolver gave
   * `null`, and the link keeps its saved values. `failed`: the resolver
   * failed, or the document rejected the values; the link keeps its values.
   */
  readonly status: "updated" | "unavailable" | "failed";
  /**
   * Why a `failed` update failed. `datasource-request-failed` means the
   * resolver failed (the cause is its error); `commit-rejected` means the
   * document rejected the values.
   */
  readonly error?: SheetwriteError;
}

function same_book(left: string, right: string): boolean {
  return left.toLowerCase() === right.toLowerCase();
}

/** Options of the external links add-on, at init or for one grid. */
export interface ExternalLinksAddonOptions {
  /** Gives the current values of a linked workbook to the Update Values button. */
  readonly resolve?: ExternalLinkResolver;
}

/**
 * The external links add-on. It gives the Edit Links panel of each grid a
 * resolver, so its Update Values button can ask the host for current values.
 * `resolve` applies to every grid; `createGrid(host, { addons:
 * { externalLinks: { resolve } } })` gives one grid its own. Without a
 * resolver, the panel lists the links and offers Change Source and Break Link
 * only.
 *
 * @example
 * ```ts
 * import { initSheetwrite } from "@sheetwrite/core";
 * import { externalLinksAddon } from "@sheetwrite/core/external-links";
 *
 * await initSheetwrite({
 *   addons: [
 *     externalLinksAddon({
 *       resolve: async ({ book }) => {
 *         const response = await fetch(`/workbooks/${encodeURIComponent(book)}/values`);
 *         return response.ok ? response.json() : null;
 *       },
 *     }),
 *   ],
 * });
 * ```
 * @returns The add-on to pass in `initSheetwrite({ addons })`.
 * @see /docs/features/formulas/authoring-and-references/
 */
export function externalLinksAddon(
  options: ExternalLinksAddonOptions = {},
): SheetwriteAddon<ExternalLinksAddonOptions> {
  return {
    name: "externalLinks",
    grid({ grid, settings }) {
      const resolve = settings?.resolve ?? options.resolve;
      if (resolve) return connectExternalLinkResolver(grid, resolve);
    },
  };
}

/**
 * The workbook's links; an absent list is empty.
 *
 * @returns One entry per linked workbook, with its saved values.
 */
export function listExternalLinks(grid: Grid): readonly ExternalLink[] {
  return grid.store.getWorkbook().externalLinks ?? [];
}

/** Every formula cell of the workbook that names one of `books`, with its source. */
function formulas_naming(
  grid: Grid,
  books: readonly string[],
): { addr: CellAddress; source: string }[] {
  const snapshot = grid.store.exportSnapshot?.();
  const found: { addr: CellAddress; source: string }[] = [];
  for (const sheet of snapshot?.sheets ?? []) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        if (cell.value.kind !== "formula") continue;
        let names = false;
        rewriteExternalSheets(cell.value.src, ({ book }) => {
          names ||= books.some((candidate) => same_book(book, candidate));
          return "";
        });
        if (!names) continue;
        found.push({
          addr: {
            sheet: sheet.id,
            row: block.startRow + cell.rowOffset,
            col: block.startCol + cell.colOffset,
          },
          source: cell.value.src,
        });
      }
    }
  }
  return found;
}

/**
 * Fetch fresh values for linked workbooks and save them in one undoable change.
 * It asks `resolve` for the current values of the links named in `books` (all
 * links when omitted), then saves them and recalculates the formulas that read
 * them, as Excel's "Update Values" does. Links whose resolver gives `null` or
 * fails keep their saved values.
 *
 * @param grid - The grid whose workbook holds the links.
 * @param resolve - Gives the current values of one linked workbook, or `null`
 *   when it is not available.
 * @param books - Names of the linked workbooks to update; all links when omitted. Case is ignored.
 * @returns One result per link asked for, in link order.
 * @throws SheetwriteError with code `aborted` when the grid is destroyed while `resolve` runs.
 */
export async function updateExternalLinks(
  grid: Grid,
  resolve: ExternalLinkResolver,
  books?: readonly string[],
): Promise<ExternalLinkUpdate[]> {
  const selected = listExternalLinks(grid).filter(
    (link) => books === undefined || books.some((book) => same_book(book, link.book)),
  );
  const results: ExternalLinkUpdate[] = [];
  const values = new Map<string, ExternalLinkSheet[]>();
  for (const link of selected) {
    try {
      const sheets = await resolve({
        book: link.book,
        target: link.target,
        sheets: link.sheets.map((sheet) => sheet.name),
      });
      if (sheets === null) {
        results.push({ book: link.book, status: "unavailable" });
      } else {
        values.set(link.book.toLowerCase(), sheets);
        results.push({ book: link.book, status: "updated" });
      }
    } catch (cause) {
      const error = new SheetwriteError(
        "datasource-request-failed",
        "external-link",
        errorMessage(
          "external-link-resolve-failed",
          `The values of ${link.book} could not be resolved`,
        ),
        { cause, context: { book: link.book } },
      );
      results.push({ book: link.book, status: "failed", error });
    }
  }
  if (values.size === 0) return results;
  // The grid can be destroyed, with its store, while the resolver runs.
  if (storeEngine(grid.store)?.isDisposed) {
    throw new SheetwriteError(
      "aborted",
      "external-link",
      errorMessage(
        "external-link-grid-destroyed",
        "The grid was destroyed while the links resolved",
      ),
    );
  }

  // The links can change while the resolver runs, so the update applies to
  // the current list.
  const links = listExternalLinks(grid).map((link) => {
    const sheets = values.get(link.book.toLowerCase());
    return sheets ? { ...link, sheets } : link;
  });
  const outcome = grid.applyTransaction({ patches: [{ op: "setExternalLinks", links }] });
  if (outcome.status === "applied") return results;

  const error = new SheetwriteError(
    "commit-rejected",
    "external-link",
    errorMessage(
      "external-link-update-rejected",
      `The document rejected the new link values (${outcome.status})`,
    ),
  );
  return results.map((result) =>
    result.status === "updated" ? { ...result, status: "failed", error } : result,
  );
}

/**
 * Point the link of `book` at another workbook. This is Excel's "Change
 * Source": formulas that name `book` name `next.book`, and the link keeps its
 * saved values until the next update. One undoable change. Returns whether
 * the document applied it.
 *
 * @param grid - The grid whose workbook holds the link.
 * @param book - Name of the linked workbook to change; case is ignored.
 * @param next - The new workbook's name, as formulas write it, and its location.
 * @returns `false` when no link has that name or the document refused the change.
 */
export function changeExternalLinkSource(
  grid: Grid,
  book: string,
  next: { readonly book: string; readonly target: string },
): boolean {
  const links = listExternalLinks(grid);
  if (!links.some((link) => same_book(link.book, book))) return false;

  const patches: DocumentOp[] = formulas_naming(grid, [book]).map(({ addr, source }) => ({
    op: "set",
    addr,
    value: {
      kind: "formula",
      src:
        rewriteExternalSheets(source, (name) =>
          same_book(name.book, book) ? externalSheetText(next.book, name.sheet) : name.text,
        ) ?? source,
    },
  }));
  patches.push({
    op: "setExternalLinks",
    links: links
      .filter((link) => same_book(link.book, book) || !same_book(link.book, next.book))
      .map((link) => (same_book(link.book, book) ? { ...link, ...next } : link)),
  });
  return grid.applyTransaction({ patches }).status === "applied";
}

/**
 * Replace formulas that read the given workbooks with their values, and remove
 * those links. Every formula that reads one of `books` gets its current value,
 * as Excel's "Break Link" does. An error value becomes its text, such as
 * `#N/A`. One undoable change. Returns whether the document applied it.
 *
 * @param grid - The grid whose workbook holds the links.
 * @param books - Names of the linked workbooks to break; case is ignored.
 * @returns `false` when the document refused the change.
 */
export function breakExternalLinks(grid: Grid, books: readonly string[]): boolean {
  const patches: DocumentOp[] = formulas_naming(grid, books).map(({ addr }) => ({
    op: "set",
    addr,
    value: { kind: "literal", value: grid.store.getCell(addr).resolved },
  }));
  patches.push({
    op: "setExternalLinks",
    links: listExternalLinks(grid).filter(
      (link) => !books.some((book) => same_book(book, link.book)),
    ),
  });
  return grid.applyTransaction({ patches }).status === "applied";
}
