import type { UnreadCells } from "../transaction-inverses.js";
import type { DocumentOp } from "../types/document.js";
import type { EditOrigin } from "./applied-rows.js";
import type { UnloadedIssue } from "./unloaded-cells.js";

/** How `StoreDataEngine.applyPatches` applies operations, and what it tells its caller. */
export interface ApplyOptions {
  remoteLoad: boolean;
  /** Takes back a refused transaction, which no limit of unsaved cells may stop. */
  isRollback?: boolean;
  /** An undo or redo, which no limit of unsaved cells may stop either. */
  isHistoryStep?: boolean;
  /**
   * A person's new edit here, which Excel's refusals stop: see `StoreDataEngine.forbid`.
   * Unlike `origin`, it leaves out one's own edits that are replayed.
   */
  ownEdit?: boolean;
  /** Whether spills keep the cells they hold. An edit that is undone or redone brings its own marks. */
  keepsSpillHolders?: boolean;
  captureChanges: boolean;
  captureDetailedChanges?: boolean;
  trustedHistory?: boolean;
  origin: EditOrigin;
  replayPivotSources?: boolean;
  /** Runs just before `operations`, one operation or a run of `set`s, apply; an issue refuses them. */
  beforeApply?: (operations: readonly DocumentOp[], index: number) => UnloadedIssue | null;
  /** Gets what undoing `operation` needs besides the operation back. */
  afterApply?: (operation: DocumentOp, restores: readonly DocumentOp[]) => void;
  /** The cells that a rollback makes unread again, in the same engine edit. */
  unread?: UnreadCells;
}
