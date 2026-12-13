import type { ClipboardController } from "./clipboard-controller.js";
import type { DocumentController } from "./document-controller.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import type { ReadWindowController } from "./read-window-controller.js";
import type { Scope } from "./scope.js";
import type { SheetwriteStore } from "./store.js";
import { resolveActiveSheet } from "./store/ranges.js";
import type { SheetId } from "./types/coordinates.js";
import type { Workbook, WorkbookSnapshot } from "./types/document.js";
import type { Grid } from "./types/grid.js";
import { loadWorkbook } from "./workbook-io.js";

/** Internal replacement seam. The grid keeps its session fields private. */
export interface DocumentReplacementHost {
  readonly grid: Grid;
  /** The grid's host, `aria-busy` while a replacement runs. */
  readonly element: HTMLElement;
  readonly store: SheetwriteStore | null;
  cancelOperations(): void;
  readonly windows: ReadWindowController;
  readonly history: DocumentController;
  readonly clipboard: ClipboardController;
  closeFind(): void;
  activate(workbook: Workbook, activeSheet: SheetId): void;
}

/** Parse outside the live document, then retire its owners only after complete validation. */
export async function replaceDocument(
  host: DocumentReplacementHost,
  source: WorkbookSnapshot | ((signal: AbortSignal) => Promise<WorkbookSnapshot>),
  run: Scope,
  signal?: AbortSignal,
): Promise<void> {
  signal?.addEventListener("abort", () => run.close(signal.reason), {
    once: true,
    signal: run.signal,
  });
  const hide_status = show_busy_status(host, run);

  try {
    signal?.throwIfAborted();
    run.signal.throwIfAborted();
    assert_replacement_allowed(host);

    const snapshot = await loadWorkbook(source, run.signal);
    run.signal.throwIfAborted();
    assert_replacement_allowed(host);

    // `replaceSnapshot` builds and hydrates the new document, and it can fail.
    // The live owners are reset only after it succeeds.
    host.store?.replaceSnapshot(snapshot);
    host.cancelOperations();
    host.windows.resetDocument();
    host.history.destroy();
    host.clipboard.cancel();
    host.closeFind();

    const workbook = host.grid.store.getWorkbook();
    host.activate(workbook, resolveActiveSheet(workbook.sheets, workbook.activeSheet));
    host.grid.clearSearch();
    host.grid.openPanel(null);
    host.grid.highlightCells(null);
    host.grid.setPresenceOverlays(null);
    host.grid.trimMemory();
  } finally {
    hide_status();
    run.close();
  }
}

/**
 * Shows "Opening workbook" as the grid's progress while a large workbook is
 * read and calculated, as Excel's status bar says "Calculating…"; Cancel
 * stops the read. The host is `aria-busy` until the work settles, unless
 * something else already holds it.
 */
function show_busy_status(host: DocumentReplacementHost, run: Scope): () => void {
  const progress = host.grid.progress({ message: "Opening workbook", cancel: () => run.close() });
  const element = host.element;
  const marks_busy = !element.hasAttribute("aria-busy");
  if (marks_busy) element.setAttribute("aria-busy", "true");

  return () => {
    progress.done();
    if (marks_busy) element.removeAttribute("aria-busy");
  };
}

function assert_replacement_allowed(host: DocumentReplacementHost): void {
  if (host.store === null || host.grid.getCommandState("importXlsx").disabled) {
    throw new SheetwriteError(
      "unavailable",
      "xlsx-import",
      errorMessage(
        "replace-needs-editable-grid",
        "Disconnect collaboration before import; import needs an editable grid-owned document without a datasource.",
      ),
    );
  }
}
