import { rangeA1 } from "./a1.js";
import { LostMerges } from "./lost-merges.js";
import { cellRange, rangeContains } from "./store/ranges.js";
import { UnloadedCells, type UnloadedIssue, unloadedCellsIssue } from "./store/unloaded-cells.js";
import type { CellAddress } from "./types/coordinates.js";
import type { CommitReason, DocumentOp, MutationIssue, Workbook } from "./types/document.js";
import type { ApplyTransactionResult, RemoteOperationOptions } from "./types/transaction.js";

/** An edit, or a part of one, that changed nothing. */
export interface EditRefusal {
  readonly issues: readonly MutationIssue[];
  readonly reason: CommitReason;
  /** The other operations of the edit were applied. */
  readonly isPartial?: boolean;
  /** What happens to a refused undo or redo step. */
  readonly undoNote?: string | undefined;
}

/**
 * Edits whose caller says why: code reads the result, paste has a notice of its
 * own, and sorting and restoring a version answer in their dialog.
 */
const EXPLAINED_BY_CALLER: Partial<Record<CommitReason, true>> = {
  api: true,
  paste: true,
  sort: true,
  restore: true,
};

export function asSentence(message: string): string {
  return message.endsWith(".") ? message : `${message}.`;
}

function refusal_text(issue: MutationIssue, is_partial: boolean): string {
  if (issue.kind === "protection") {
    const range = rangeA1(issue.range.start, issue.range.end);
    return is_partial
      ? `${range} is protected and was left as it is.`
      : `${range} is protected, so nothing was changed.`;
  }
  if (
    issue.kind === "resource-limit" &&
    (issue.resource === "encoded-bytes" || issue.resource === "operations")
  ) {
    return "This change is too large to make in one step, so nothing was changed. Try it on fewer cells.";
  }
  return asSentence(issue.message);
}

export interface RefusedEditDeps {
  /** In sheet rows; the first cell of a merge. */
  activeCell: () => CellAddress | null;
  isLoading: (addr: CellAddress) => boolean;
  /** The user can have scrolled away from the cell they typed into. */
  revealActiveCell: () => void;
  notify: (message: string) => void;
}

/**
 * Why an edit changed nothing: beside the active cell while that one loads, and in a notice
 * otherwise.
 */
export class RefusedEdit {
  private shown: { readonly addr: CellAddress; readonly message: string } | null = null;

  private is_left_to_caller = false;

  private readonly lost_merges: LostMerges;

  constructor(private readonly deps: RefusedEditDeps) {
    this.lost_merges = new LostMerges(deps.notify);
  }

  /** Applies edits from outside, and tells the person which merged cells that split. */
  applyRemote(
    store: { getWorkbook(): Workbook },
    document: {
      applyRemoteOperations(
        operations: readonly DocumentOp[],
        options: RemoteOperationOptions,
      ): ApplyTransactionResult;
    },
    operations: readonly DocumentOp[],
    options: RemoteOperationOptions,
  ): ApplyTransactionResult {
    return this.lost_merges.watch(store, operations, options.localReplay === true, () =>
      document.applyRemoteOperations(operations, options),
    );
  }

  /** Runs `edit`, whose caller reads the result and shows a refusal itself. */
  leaveToCaller(edit: () => ApplyTransactionResult): ApplyTransactionResult {
    this.is_left_to_caller = true;
    try {
      return edit();
    } finally {
      this.is_left_to_caller = false;
    }
  }

  onRefused(refusal: EditRefusal): void {
    if (!this.is_left_to_caller && !EXPLAINED_BY_CALLER[refusal.reason]) this.show(refusal);
  }

  /** Shows a refused edit of the grid's own UI, which has no other place for it. */
  explain(result: ApplyTransactionResult): void {
    if (result.status === "rejected") this.show({ issues: result.issues });
  }

  /** Nobody can edit the cell at `address` before its content is here, and he asks again. */
  refuseLoading(address: CellAddress, is_here: boolean): void {
    if (is_here)
      this.deps.notify(`${rangeA1(address, address)} has loaded. Open it again to edit it.`);
    else this.show_loading(unloadedCellsIssue(new UnloadedCells([cellRange(address)]), 0));
  }

  private show(refusal: Omit<EditRefusal, "reason">): void {
    const { issues, isPartial: is_partial = false, undoNote: undo_note } = refusal;
    const loading = issues.find((issue) => issue.kind === "incomplete-data");
    if (loading && undo_note === undefined) return this.show_loading(loading);

    // The sheet tabs show these beside the tab, and `runSheetKey` in a notice.
    const issue = issues.find(({ kind }) => kind !== "sheet-lifecycle");
    if (issue === undefined) return;
    const text = refusal_text(issue, is_partial);
    this.deps.notify(undo_note === undefined ? text : `${text} ${undo_note}`);
  }

  private show_loading({ ranges, message }: UnloadedIssue): void {
    const addr = this.deps.activeCell();
    if (!addr || !ranges.some((range) => rangeContains(range, addr))) {
      this.deps.notify(message);
      return;
    }
    this.shown = { addr, message };
    this.deps.revealActiveCell();
  }

  /** It ends when the user moves on or the cell loads. */
  message(): string | null {
    if (!this.shown) return null;
    const { addr, message } = this.shown;
    const active = this.deps.activeCell();
    if (
      active?.sheet === addr.sheet &&
      active.row === addr.row &&
      active.col === addr.col &&
      this.deps.isLoading(addr)
    ) {
      return message;
    }
    this.shown = null;
    return null;
  }
}
