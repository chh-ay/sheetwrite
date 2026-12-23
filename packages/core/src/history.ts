import { lineEditNumbers } from "./a1.js";
import {
  type AxisChange,
  type AxisResize,
  axisResize,
  crossLines,
  type ChangeSequence,
  indexAfterChange,
  isSwap,
  isLineOperation,
  isResizeOperation,
  movedOperations,
  movedReverse,
  type LineCrossing,
  type LineOperation,
} from "./axis-resize.js";
import {
  formulaEdit,
  addChange,
  type FormulaChange,
  linesChange,
  withFollowedFormulas,
} from "./history-formulas.js";
import { type PeerItems, withoutItemsOfPeer } from "./history-items.js";
import { settingsAfterEdit } from "./history-settings.js";
import { editedCells, isAxisEdit, movedBlock, movedCellBounds } from "./operation-facts.js";
import { areasAfter, CellAreas, reachOf } from "./others-cells.js";
import { pivotAxisPlan, pivotSpanAfterMove, rebasePivot } from "./pivot.js";
import {
  blockPiece,
  cellCount,
  columnCount,
  operationPieces,
  piecesAfterChange,
  type RangePiece,
  wholeRange,
} from "./range-pieces.js";
import { decodeRestoreBlock } from "./restore-block.js";
import { rowOrderAfter } from "./row-order.js";
import type { MoveCellsOperation } from "./store/move-cells.js";
import { objectOperationAfterEdit } from "./store/object-changes.js";
import { normalizedRange, rangesIntersect } from "./store/ranges.js";
import type { TransactionPreparation } from "./transaction-preparation.js";
import type { CellAddress, Range, SheetId } from "./types/coordinates.js";
import type { CommitReason, DocumentOp } from "./types/document.js";
import type { PivotDefinition } from "./types/pivot.js";

export type HistoryPart =
  | { kind: "patches"; patches: DocumentOp[] }
  | {
      kind: "rangeSnapshot";
      range: Range;
      byteLength: number;
      toPatch: (
        range: Range,
        preparation?: TransactionPreparation,
      ) => Extract<DocumentOp, { op: "setBlock" }>;
      dispose: () => void;
      /** What a peer's edits left of `range`; unset while it is whole. */
      pieces?: readonly RangePiece[];
      /** The peer's edits its formulas follow once undo writes them as text. */
      changes?: FormulaChange[];
    };

export type HistoryAction = HistoryPart[];

interface UndoEntry {
  undo: HistoryAction;
  redo: DocumentOp[];
  /** The step's name, such as "Paste", for the status bar after undo or redo. */
  name: string;
  /** A peer deleted cells the step wrote or lines it added. */
  shortened?: boolean;
  /** A peer moved the same lines or took cells that the step moved apart, so nothing can apply it. */
  given_up?: boolean;
  /** A peer edited the document since `undo` and `redo` were read from it. */
  others_wrote?: boolean;
  /** The cells where peers wrote since, on the sheet that the step applies to next. */
  others_cells?: CellAreas;
  /** Why the last undo of the step was refused. */
  refusal?: string;
}

/** An entry undo or redo applies: the parts to apply and the step's name. */
export interface HistoryStep {
  readonly action: HistoryAction;
  readonly name: string;
  readonly shortened: boolean;
  /** Nothing can apply the step any more, nor the ones behind it, which are gone. */
  readonly givenUp?: boolean;
  /** A peer edited since: see {@link UndoManager.replaceOpposite}. */
  readonly othersWrote?: boolean | undefined;
  /** See {@link spareOthersCells}. */
  readonly othersCells?: readonly Range[] | undefined;
  /** How many cells it left alone, because someone else has written them since. */
  readonly spared?: number;
  /** Why the last undo of the step was refused. */
  readonly refusal?: string | undefined;
}

/** Excel's undo-list names for the commits that say what they did. */
const REASON_STEPS: Partial<Record<CommitReason, string>> = {
  "edit-blur": "Typing",
  "edit-enter": "Typing",
  "edit-tab": "Typing",
  "edit-programmatic": "Typing",
  paste: "Paste",
  clear: "Clear",
  fill: "Auto Fill",
  replace: "Replace",
  sort: "Sort",
  restore: "Restore Version",
};

/** Excel's undo-list names for the other commits, by their first such operation. */
const OPERATION_STEPS: Partial<Record<DocumentOp["op"], string>> = {
  addRows: "Insert Rows",
  removeRows: "Delete Rows",
  moveRows: "Move Rows",
  removeColumns: "Delete Columns",
  moveColumns: "Move Columns",
  moveCells: "Move",
  setColumn: "Column Format",
  setRowMeta: "Row Format",
  addMerge: "Merge Cells",
  removeMerge: "Unmerge Cells",
  setRangeStyle: "Format Cells",
  addSheet: "Insert Sheet",
  removeSheet: "Delete Sheet",
  renameSheet: "Rename Sheet",
  moveSheet: "Move Sheet",
  setSheetVisibility: "Hide Sheet",
  setNote: "Edit Note",
};

/**
 * The name undo and redo show for a commit: "Typing", "Paste", "Insert Rows"
 * and so on, as Excel's undo list names its steps; "Change" when nothing
 * names it.
 */
export function historyStepName(reason: CommitReason, operations: readonly DocumentOp[]): string {
  const named = REASON_STEPS[reason];
  if (named !== undefined) return named;

  // Typing or formatting past the sheet's columns first adds them, so a later
  // operation names the step when one does.
  let adds_columns = false;
  for (const operation of operations) {
    if (operation.op === "addColumns") {
      adds_columns = true;
      continue;
    }
    const step = OPERATION_STEPS[operation.op];
    if (step !== undefined) return step;
  }
  return adds_columns ? "Insert Columns" : "Change";
}

/** A peer's edits, in the coordinates of one point in the user's history. */
interface CarriedEdits {
  readonly edits: ChangeSequence;
  /** The row or column count after them. */
  readonly extent: number;
  /** The name that formulas use for the edited sheet. */
  readonly sheetName: string;
}

/** Operations moved past a peer's edits, and those edits as they apply after the operations. */
interface Rebased<Step> {
  readonly moved: Step[];
  readonly change: CarriedEdits;
}

/** How a row or column operation of a step moves past the peer's edits; null when it can't. */
type LineStep = (operation: LineOperation, change: CarriedEdits) => Rebased<DocumentOp> | null;

interface PassedLines {
  readonly crossing: LineCrossing;
  readonly before: CarriedEdits;
}

type AddressMapper = (addr: CellAddress) => CellAddress | null;
type PivotMapper = (pivot: PivotDefinition, owner: SheetId) => PivotDefinition;

/** A recorded pivot whose anchor `deletion` moved to the fallback. */
interface FallbackAnchor {
  readonly deletion: AxisResize;
  /** The pivot before the delete, which the matching insert restores exactly. */
  readonly before: PivotDefinition;
}

export interface HistoryResourceStats {
  readonly undoEntries: number;
  readonly redoEntries: number;
  readonly retainedSnapshots: number;
  /** Engine-reported payload bytes; excludes cloned formula ASTs and JS patch history. */
  readonly retainedSnapshotBytes: number;
}

/** Retains recent transaction-level undo resources without allowing unbounded history growth. */
const DEFAULT_HISTORY_LIMIT = 200;
/**
 * A numeric range snapshot reports about 13 bytes per captured cell, so the
 * entry count alone allows 200 million-cell clears (2.6 GB). This payload-byte
 * budget keeps about twenty of them, except the newest entry is always kept.
 * It is not a total history-memory ceiling: engine accounting excludes cloned
 * formula ASTs, and JS patch inverses/redo payloads are only entry-count bounded.
 */
const DEFAULT_HISTORY_SNAPSHOT_BYTES = 256 * 1024 * 1024;

/**
 * Bounded undo/redo over document transactions. Destructive bulk edits may
 * retain opaque store-local range resources, which are materialized into a
 * serializable `setBlock` only when undo executes. History drops its oldest
 * entries when it exceeds either the entry count or reported snapshot payload bytes.
 */
export class UndoManager {
  private readonly undo_stack: UndoEntry[] = [];
  private readonly redo_stack: UndoEntry[] = [];
  /**
   * Snapshot payload bytes of the undo stack, kept as entries come and go so
   * an edit does not sum the whole stack again. Every change to `undo_stack`
   * goes through `push_undo`, `pop_undo`, `evict_oldest`, `rebaseAxis` or `clear`.
   */
  private undo_snapshot_bytes = 0;
  /**
   * Recorded pivots whose deleted anchor fell back, keyed by the rebased
   * definition. When the peer undoes the delete, it inserts the same span, which would push the
   * fallback anchor `count` cells past its old place. Any later rewrite replaces
   * the key, so a record only applies while nothing else moved the pivot.
   */
  private readonly fallback_anchors = new WeakMap<PivotDefinition, FallbackAnchor>();

  /**
   * The newest entry while a commit of the same user action may still join
   * it (see {@link push}): set by a fresh push, cleared by anything else that
   * changes history and by a remote operation ({@link seal}).
   */
  private joinable: UndoEntry | null = null;

  constructor(private readonly limit = DEFAULT_HISTORY_LIMIT) {}

  /**
   * Record an applied edit named `name`. A fresh edit disposes the discarded
   * redo stack. With `join` from {@link joinToken}, taken right after the
   * previous push, the edit joins that entry, so one undo reverts both, as a
   * pivot change, the column widths it fits and the cells its "There's
   * already data here" prompt clears do; later commits passing the same
   * token join it too. A stale token, from before another push, an undo, a
   * redo or a remote operation, records an entry of its own.
   */
  push(undo: HistoryAction, redo: DocumentOp[], name: string, join?: object | null): void {
    if (undo.length === 0) return;

    const top = this.undo_stack.at(-1);
    if (join != null && join === this.joinable && top === join) {
      this.undo_snapshot_bytes += entry_snapshot_bytes({ undo, redo, name });
      // The later edit's inverse runs first.
      top.undo = [...undo, ...top.undo];
      top.redo = [...top.redo, ...redo];
      this.evict_oldest();
      return;
    }

    const entry = { undo, redo, name };
    this.push_undo(entry);
    for (const stale of this.redo_stack) dispose_entry(stale);
    this.redo_stack.length = 0;
    this.evict_oldest();
    this.joinable = entry;
  }

  /** What a commit passes to {@link push} to join the entry the last push made; null when none may. */
  get joinToken(): object | null {
    return this.joinable;
  }

  /** End the join window: a remote operation applied between the two commits. */
  seal(): void {
    this.joinable = null;
  }

  private evict_oldest(): void {
    while (
      this.undo_stack.length > 1 &&
      (this.undo_stack.length > this.limit ||
        this.undo_snapshot_bytes > DEFAULT_HISTORY_SNAPSHOT_BYTES)
    ) {
      const oldest = this.undo_stack.shift();
      if (!oldest) break;
      this.undo_snapshot_bytes -= entry_snapshot_bytes(oldest);
      dispose_entry(oldest);
    }
  }

  /** Every change of the undo stack goes through here and {@link pop_undo}, and ends a join window. */
  private push_undo(entry: UndoEntry): void {
    this.undo_stack.push(entry);
    this.undo_snapshot_bytes += entry_snapshot_bytes(entry);
    this.joinable = null;
  }

  private pop_undo(): UndoEntry | undefined {
    const entry = this.undo_stack.pop();
    if (entry) this.undo_snapshot_bytes -= entry_snapshot_bytes(entry);
    this.joinable = null;
    return entry;
  }

  /**
   * Move every step past a row or column edit that a peer made: an insert, a delete or a move. A step's undo
   * applies to the sheet right after the step and its redo to the sheet right
   * before it, so the edit is carried back from step to step. The user's own
   * edits, undo and redo move nothing: when their turn comes, the sheet is
   * again as each step left it. `extent` is the sheet's row or column count
   * right after the edit.
   */
  rebaseAxis(edit: AxisChange, extent: number, sheetName: string): void {
    this.joinable = null;
    const change: CarriedEdits = { edits: [edit], extent, sheetName };

    this.rebase_entries(this.undo_stack, change, (entry, after) => {
      const crossings: PassedLines[] = [];
      const undo = this.rebase_action(entry.undo, after, crossing_step(crossings));
      const redo =
        undo && this.rebase_operations(entry.redo, undo.change, returning_step(crossings));
      if (!redo) return null;

      entry.undo = undo.moved;
      entry.redo = redo.moved;
      return undo.change;
    });
    this.rebase_entries(this.redo_stack, change, (entry, before) => {
      const crossings: PassedLines[] = [];
      const redo = this.rebase_operations(entry.redo, before, crossing_step(crossings));
      const undo = redo && this.rebase_action(entry.undo, redo.change, returning_step(crossings));
      if (!undo) return null;

      entry.redo = redo.moved;
      entry.undo = undo.moved;
      return redo.change;
    });
    // Rebasing can drop snapshots that left the sheet and entries left empty,
    // so the bytes are counted again.
    this.undo_snapshot_bytes = 0;
    for (const entry of this.undo_stack) this.undo_snapshot_bytes += entry_snapshot_bytes(entry);
  }

  /** Leaves out of every step what it would write over the `items` that a peer just wrote. */
  keepPeerItems(items: PeerItems): void {
    this.joinable = null;

    for (const entries of [this.undo_stack, this.redo_stack]) {
      let written = items;
      for (const entry of [...entries].reverse()) {
        const redo = { kind: "patches" as const, patches: entry.redo };
        const parts = entries === this.undo_stack ? [...entry.undo, redo] : [redo, ...entry.undo];
        const is_undo_first = entries === this.undo_stack;
        let after_first = written;

        for (const part of parts) {
          if (part.kind !== "patches") continue;

          const rest = withoutItemsOfPeer(part.patches, written);
          if (rest.kept.length < part.patches.length) entry.shortened = true;
          part.patches = rest.kept;
          written = rest.written;
          // The first half leads to the coordinates of the step before this one.
          if (is_undo_first ? part !== redo : part === redo) after_first = written;
        }

        entry.undo = entry.undo.filter(
          (part) => part.kind !== "patches" || part.patches.length > 0,
        );
        entry.redo = redo.patches;
        this.empty_if_one_sided(entry);
        written = after_first;
      }
    }
  }

  /** Writes the name a peer gave `sheet` into the saved formulas. */
  renameSheet(sheet: SheetId, from: string, to: string): void {
    const change: FormulaChange = { kind: "renamed", from, to };

    for (const entries of [this.undo_stack, this.redo_stack]) {
      for (const entry of [...entries].reverse()) {
        const redo = { kind: "patches" as const, patches: entry.redo };
        const parts = entries === this.undo_stack ? [...entry.undo, redo] : [redo, ...entry.undo];
        const passed = follow_until_rename(parts, sheet, change);
        entry.redo = redo.patches;

        // Before the user's own rename of the sheet, the steps use the name that one replaced.
        if (!passed) break;
      }
    }
  }

  private rebase_entries(
    entries: UndoEntry[],
    newest: CarriedEdits,
    rebase: (entry: UndoEntry, change: CarriedEdits) => CarriedEdits | null,
  ): void {
    let change = newest;
    for (let index = entries.length - 1; index >= 0 && change.edits.length > 0; index--) {
      const entry = entries[index];
      if (!entry) continue;
      if (entry.others_cells) {
        const { edits } = change;
        const pieces = pieces_after(entry.others_cells.list().map(wholeRange), edits);
        entry.others_cells = new CellAreas(pieces.map(({ range }) => range));
      }
      const size = entry_size(entry);
      const passed = rebase(entry, change);
      if (!passed) {
        this.give_up(entries, index);
        return;
      }

      change = passed;
      if (entry_size(entry) < size) entry.shortened = true;
      this.empty_if_one_sided(entry);
    }
  }

  /** Gives up the step at `index` and the ones behind it, which would write to the wrong cells. */
  private give_up(entries: UndoEntry[], index: number): void {
    for (const entry of entries.slice(0, index + 1)) dispose_entry(entry);
    const { name } = entries[index]!;

    entries.splice(0, index + 1, { undo: [], redo: [], name, given_up: true });
  }

  /** A step that lost its undo or its redo does nothing; it stays, so that undoing it does not undo the step before it instead. */
  private empty_if_one_sided(entry: UndoEntry): void {
    if (entry.undo.length > 0 && entry.redo.length > 0) return;

    dispose_entry(entry);
    entry.undo = [];
    entry.redo = [];
  }

  private rebase_action(
    action: HistoryAction,
    before: CarriedEdits,
    pass_lines: LineStep,
  ): Rebased<HistoryPart> | null {
    const moved: HistoryAction = [];
    let change = before;
    for (const part of action) {
      if (part.kind === "patches") {
        const operations = this.rebase_operations(part.patches, change, pass_lines);
        if (!operations) return null;

        change = operations.change;
        if (operations.moved.length > 0) moved.push({ kind: "patches", patches: operations.moved });
        continue;
      }

      if (change.edits.length > 0) {
        part.pieces = pieces_after(snapshot_pieces(part), change.edits);
        part.changes ??= [];
        for (const edit of change.edits) {
          addChange(part.changes, linesChange(edit, change.sheetName));
        }
      }
      if (part.pieces?.length === 0) part.dispose();
      else moved.push(part);
    }
    return { moved, change };
  }

  private rebase_operations(
    operations: readonly DocumentOp[],
    before: CarriedEdits,
    pass_lines: LineStep,
  ): Rebased<DocumentOp> | null {
    const moved: DocumentOp[] = [];
    let change = before;
    for (const operation of operations) {
      if (isLineOperation(operation)) {
        const passed = pass_lines(operation, change);
        if (!passed) return null;

        moved.push(...passed.moved);
        change = passed.change;
        continue;
      }

      if (operation.op === "renameSheet" && operation.sheet === change.edits[0]?.sheet) {
        moved.push(operation);
        change = { ...change, sheetName: operation.name };
        continue;
      }

      let rebased: DocumentOp[] = [operation];
      for (const edit of change.edits) {
        const map_pivot = this.pivot_mapper(edit, change.extent);
        const lines = linesChange(edit, change.sheetName);
        const placed = rebase_patches(rebased, edit, map_pivot);
        if (!placed) return null;

        rebased = placed.map((patch) => withFollowedFormulas(patch, lines));
      }
      moved.push(...rebased);
    }
    return { moved, change };
  }

  private pivot_mapper(edit: AxisChange, extent: number): PivotMapper {
    const { sheet, axis, at } = edit;
    const remap = indexAfterChange(edit);
    // As in the store, a deleted anchor stays inside the sheet, so the entry still applies.
    const anchor_fallback = Math.max(0, Math.min(at, extent - 1));
    const span = isSwap(edit) ? pivotSpanAfterMove(at, edit.first, at + edit.second) : undefined;
    const plan = pivotAxisPlan({ sheet, axis, remap, anchorFallback: anchor_fallback, span });

    // A move deletes no anchor.
    if (isSwap(edit)) return (pivot, owner) => rebasePivot(pivot, owner, plan);

    return (pivot, owner) => {
      const recorded = this.fallback_anchors.get(pivot);
      if (
        recorded &&
        recorded.deletion.sheet === sheet &&
        recorded.deletion.axis === axis &&
        recorded.deletion.at === at &&
        recorded.deletion.delta === -edit.delta
      ) {
        return recorded.before;
      }

      const after = rebasePivot(pivot, owner, plan);
      const anchor = axis === "row" ? pivot.anchor.row : pivot.anchor.col;
      if (owner === sheet && remap(anchor) === null) {
        this.fallback_anchors.set(after, { deletion: edit, before: pivot });
      }
      return after;
    };
  }

  undo(): HistoryStep | null {
    const entry = this.pop_undo();
    if (!entry) return null;

    if (entry.given_up) return given_up_step(entry);

    // It counts for this undo only: a later one may be refused anew.
    const { refusal } = entry;
    delete entry.refusal;

    this.redo_stack.push(entry);
    return {
      action: entry.undo,
      name: entry.name,
      shortened: entry.shortened === true,
      othersWrote: entry.others_wrote,
      othersCells: entry.others_cells?.list(),
      refusal,
    };
  }

  /** Restore the most recently moved undo entry after its transaction was rejected. */
  restoreUndo(): void {
    const entry = this.redo_stack.pop();
    if (entry) this.push_undo(entry);
  }

  /**
   * Someone else wrote these cells. Each step keeps them where they are on the
   * sheet that it applies to, so they go back from step to step.
   */
  keepOthersCells(written: readonly Range[]): void {
    for (const entries of [this.undo_stack, this.redo_stack]) {
      let areas = written;

      for (const entry of [...entries].reverse()) {
        if (areas.length === 0) break;
        for (const area of areas) {
          if (!can_reach(entry, area)) continue;
          entry.others_cells ??= new CellAreas();
          entry.others_cells.add(area);
        }

        const lists =
          entries === this.undo_stack
            ? entry.undo.flatMap((part) => (part.kind === "patches" ? [part.patches] : []))
            : [entry.redo];
        for (const list of lists) areas = reachOf(list).moving.reduce(areasAfter, areas);
      }
    }
  }

  /** The step that undo or redo just applied left out what others wrote, for good. */
  spare(direction: "undo" | "redo", action: HistoryAction): void {
    if (direction === "undo") {
      const entry = this.redo_stack.at(-1);
      if (!entry) return;
      entry.undo = action;
      if (action.length === 0) entry.redo = [];
      return;
    }

    const entry = this.pop_undo();
    if (!entry) return;
    const redo = materializeHistoryAction(action);
    if (redo.length === 0) dispose_entry(entry);
    this.push_undo({ ...entry, redo, undo: redo.length === 0 ? [] : entry.undo });
  }

  /** Undo of the step was refused; it stays on the undo stack, with the reason. */
  refuseUndo(reason: string): void {
    this.restoreUndo();
    const entry = this.undo_stack.at(-1);
    if (entry) entry.refusal = reason;
  }

  /** Someone else's edit applied. */
  othersWrote(): void {
    for (const entry of [...this.undo_stack, ...this.redo_stack]) entry.others_wrote = true;
  }

  /**
   * Replaces what brings the step back that undo or redo just applied, so that
   * the two always lead back to the same document: the step may have replaced
   * or deleted what others wrote since.
   */
  replaceOpposite(direction: "undo" | "redo", opposite: HistoryAction): void {
    if (direction === "undo") {
      const entry = this.redo_stack.at(-1);
      if (entry) {
        entry.redo = materializeHistoryAction(opposite);
        delete entry.others_wrote;
        delete entry.others_cells;
      }
      dispose_parts(opposite);
      return;
    }

    const entry = this.pop_undo();
    if (!entry) return;
    dispose_entry(entry);
    const { others_wrote: _wrote, others_cells: _cells, ...own } = entry;
    this.push_undo({ ...own, undo: opposite });
  }

  /** Whether the step taken last from the undo stack put cells in other places. */
  get undoneMovesCells(): boolean {
    return this.redo_stack.at(-1)?.redo.some(moves_cells) ?? false;
  }

  /**
   * Gives up the step taken last from the undo stack. When it put cells in other places, the steps
   * before it go too: they would write to the wrong ones.
   */
  giveUpUndone(): void {
    if (this.undoneMovesCells) {
      for (const entry of this.undo_stack.splice(0)) dispose_entry(entry);
      this.undo_snapshot_bytes = 0;
      this.joinable = null;
    }

    this.discardUndone();
  }

  /** Drop the undo entry moved last, which nothing may apply again. */
  discardUndone(): void {
    const entry = this.redo_stack.pop();
    if (entry) dispose_entry(entry);
  }

  redo(): HistoryStep | null {
    const entry = this.redo_stack.pop();
    if (!entry) return null;
    if (entry.given_up) return given_up_step(entry);

    this.push_undo(entry);
    return {
      action: entry.redo.length > 0 ? [{ kind: "patches", patches: entry.redo }] : [],
      name: entry.name,
      shortened: entry.shortened === true,
      othersWrote: entry.others_wrote,
      othersCells: entry.others_cells?.list(),
    };
  }

  /** Restore the most recently moved redo entry after its transaction was rejected. */
  restoreRedo(): void {
    const entry = this.pop_undo();
    if (entry) this.redo_stack.push(entry);
  }

  clear(): void {
    for (const entry of this.undo_stack) dispose_entry(entry);
    for (const entry of this.redo_stack) dispose_entry(entry);
    this.undo_stack.length = 0;
    this.undo_snapshot_bytes = 0;
    this.redo_stack.length = 0;
    this.joinable = null;
  }

  get canUndo(): boolean {
    return this.undo_stack.length > 0;
  }

  /** The newest undo entry, by identity: the edit the next {@link undo} reverts. */
  get lastUndo(): object | null {
    return this.undo_stack.at(-1) ?? null;
  }

  get canRedo(): boolean {
    return this.redo_stack.length > 0;
  }
  /** The newest redo entry, by identity: the edit the next {@link redo} applies again. */
  get lastRedo(): object | null {
    return this.redo_stack.at(-1) ?? null;
  }

  /** On-demand aggregate; retained history never emits per-cell allocation events. */
  getResourceStats(): HistoryResourceStats {
    let retained_snapshots = 0;
    let retained_snapshot_bytes = 0;
    for (const stack of [this.undo_stack, this.redo_stack]) {
      for (const entry of stack) {
        for (const part of entry.undo) {
          if (part.kind !== "rangeSnapshot") continue;
          retained_snapshots += 1;
        }
        retained_snapshot_bytes += entry_snapshot_bytes(entry);
      }
    }
    return {
      undoEntries: this.undo_stack.length,
      redoEntries: this.redo_stack.length,
      retainedSnapshots: retained_snapshots,
      retainedSnapshotBytes: retained_snapshot_bytes,
    };
  }
}

function given_up_step({ name }: UndoEntry): HistoryStep {
  return { action: [], name, shortened: true, givenUp: true };
}

/** The cells and lines an entry names, to see whether a peer's edit took some of them. */
function entry_size(entry: UndoEntry): number {
  let size = 0;
  const count = (operation: DocumentOp): void => {
    const range = editedCells(operation);
    if (range) size += cellCount(range);
    else size += isResizeOperation(operation) ? Math.abs(axisResize(operation).delta) : 1;
  };
  for (const part of entry.undo) {
    if (part.kind === "patches") part.patches.forEach(count);
    else for (const { range } of snapshot_pieces(part)) size += cellCount(range);
  }
  entry.redo.forEach(count);
  return size;
}

/** False when it met the user's own rename of `sheet`. */
function follow_until_rename(
  parts: readonly HistoryPart[],
  sheet: SheetId,
  change: FormulaChange,
): boolean {
  for (const part of parts) {
    if (part.kind === "rangeSnapshot") {
      part.changes ??= [];
      addChange(part.changes, change);
      continue;
    }

    const own = part.patches.findIndex(
      (patch) => patch.op === "renameSheet" && patch.sheet === sheet,
    );
    const passed = own < 0 ? part.patches.length : own;
    part.patches = part.patches.map((patch, index) =>
      index < passed ? withFollowedFormulas(patch, change) : patch,
    );

    if (own >= 0) return false;
  }

  return true;
}

type RangeSnapshotPart = Extract<HistoryPart, { kind: "rangeSnapshot" }>;

function snapshot_pieces(part: RangeSnapshotPart): readonly RangePiece[] {
  return part.pieces ?? [wholeRange(part.range)];
}

function pieces_after(pieces: readonly RangePiece[], edits: ChangeSequence): readonly RangePiece[] {
  let left = pieces;
  for (const edit of edits) left = left.flatMap((piece) => piecesAfterChange(piece, edit));
  return left;
}

function snapshot_patches(
  part: RangeSnapshotPart,
  preparation: TransactionPreparation | undefined,
): DocumentOp[] {
  const { changes = [] } = part;
  const followed = (patch: DocumentOp) => changes.reduce(withFollowedFormulas, patch);

  const [first, ...others] = snapshot_pieces(part);
  if (!first) return [];

  if (others.length === 0 && cellCount(first.range) === cellCount(part.range)) {
    return [followed(part.toPatch(first.range, preparation))];
  }

  const whole = part.toPatch(part.range);
  return [first, ...others].map((piece) => followed(blockPiece(whole, piece)));
}

function entry_snapshot_bytes(entry: UndoEntry): number {
  let bytes = 0;
  for (const part of entry.undo) if (part.kind === "rangeSnapshot") bytes += part.byteLength;
  return bytes;
}
export function materializeHistoryAction(
  action: HistoryAction,
  preparation?: TransactionPreparation,
): DocumentOp[] {
  const patches: DocumentOp[] = [];
  for (const part of action) {
    if (part.kind === "patches") patches.push(...part.patches);
    else patches.push(...snapshot_patches(part, preparation));
  }
  return patches;
}

/** Whether an operation changes on which row or column cells lie. */
function moves_cells_on_sheet(operation: DocumentOp): boolean {
  return isAxisEdit(operation) || operation.op === "moveCells" || operation.op === "permuteRows";
}

/** Whether an operation changes on which row, column or sheet cells lie. */
function moves_cells(operation: DocumentOp): boolean {
  return (
    moves_cells_on_sheet(operation) ||
    operation.op === "addSheet" ||
    operation.op === "removeSheet" ||
    operation.op === "renameSheet"
  );
}

/** Whether undo or redo of `entry` can write, move or delete cells of `area`. */
function can_reach(entry: UndoEntry, area: Range): boolean {
  const reached = (operations: readonly DocumentOp[]): boolean => {
    const { written } = reachOf(operations);
    const range = written?.get(area.sheet);
    return written === null || (range !== undefined && rangesIntersect(range, area));
  };

  return (
    reached(entry.redo) ||
    entry.undo.some((part) =>
      part.kind === "patches"
        ? reached(part.patches)
        : snapshot_pieces(part).some(({ range }) => rangesIntersect(range, area)),
    )
  );
}

function dispose_parts(action: HistoryAction): void {
  for (const part of action) {
    if (part.kind === "rangeSnapshot") part.dispose();
  }
}

function dispose_entry(entry: UndoEntry): void {
  dispose_parts(entry.undo);
}

/** For the half of a step that applies to the sheet as it is now. */
function crossing_step(crossings: PassedLines[]): LineStep {
  return (operation, change) => {
    const crossing = crossLines(operation, change.edits);
    if (!crossing) return null;

    crossings.push({ crossing, before: change });
    const { own, ours_after, theirs_after } = crossing;
    const is_along = change.edits.some(
      (edit) => edit.sheet === own.sheet && edit.axis === own.axis,
    );
    const added = ours_after.reduce((sum, ours) => sum + (isSwap(ours) ? 0 : ours.delta), 0);
    return {
      moved: movedOperations(operation, crossing),
      change: {
        ...change,
        edits: theirs_after,
        extent: change.extent + (is_along ? added : 0),
      },
    };
  };
}

/** For the other half, which takes the same operations back, last one first. */
function returning_step(crossings: PassedLines[]): LineStep {
  return (operation) => {
    const passed = crossings.pop();
    if (!passed) throw new Error("An undo step and its redo change different rows or columns");
    return { moved: movedReverse(operation, passed.crossing), change: passed.before };
  };
}

function address_mapper(edit: AxisChange): AddressMapper {
  const remap = indexAfterChange(edit);
  return (addr) => rebase_addr(addr, edit.sheet, edit.axis, remap);
}

/** Null when the edit deleted a corner of the range, or moved lines in it or out of it. */
function rebase_range(range: Range, edit: AxisChange): Range | null {
  if (isSwap(edit)) {
    const [whole, ...others] = piecesAfterChange(wholeRange(range), edit);
    return whole && others.length === 0 ? whole.range : null;
  }

  const map_addr = address_mapper(edit);
  const start = map_addr({ sheet: range.sheet, ...range.start });
  const end = map_addr({ sheet: range.sheet, ...range.end });
  if (!start || !end) return null;
  return {
    sheet: start.sheet,
    start: { row: start.row, col: start.col },
    end: { row: end.row, col: end.col },
  };
}

/** A cut whose cells and target `edit` left in one piece each; null when it took one of them apart. */
function cut_after(patch: MoveCellsOperation, edit: AxisChange): MoveCellsOperation | null {
  const whole_after = (range: Range): Range | null => {
    const [first, ...others] = piecesAfterChange(wholeRange(range), edit);
    return first && others.length === 0 && cellCount(first.range) === cellCount(range)
      ? first.range
      : null;
  };

  if (!movedCellBounds(patch).every(whole_after)) return null;

  const range = whole_after(normalizedRange(patch.range));
  const target = whole_after(movedBlock(patch));
  return range && target && { ...patch, range, to: { sheet: target.sheet, ...target.start } };
}

/** Null when a peer's edit took apart what an operation moves, so that it has no exact place. */
function rebase_patches(
  patches: readonly DocumentOp[],
  edit: AxisChange,
  map_pivot: PivotMapper,
): DocumentOp[] | null {
  const map_addr = address_mapper(edit);
  const out: DocumentOp[] = [];
  for (const packed of patches) {
    const patch: DocumentOp =
      packed.op === "restoreBlock"
        ? { op: "setBlock", range: packed.range, block: decodeRestoreBlock(packed) }
        : packed;

    switch (patch.op) {
      case "set": {
        const addr = map_addr(patch.addr);
        if (addr) out.push({ ...patch, addr });
        break;
      }

      case "setRange":
      case "setBlock":
      case "setRangeStyle":
      case "clearRange":
        out.push(...operationPieces(patch, piecesAfterChange(wholeRange(patch.range), edit)));
        break;

      case "permuteRows":
        out.push(...(rowOrderAfter(patch, edit) ?? []));
        break;

      case "moveCells": {
        const cut = cut_after(patch, edit);
        if (!cut) return null;
        out.push(cut);
        break;
      }

      case "setColumn": {
        const addr = map_addr({ sheet: patch.sheet, row: 0, col: patch.col });
        if (addr) out.push({ ...patch, col: addr.col });
        break;
      }

      case "addTable": {
        const range = rebase_range(patch.table.range, edit);
        if (range && columnCount(range) === patch.table.columns.length) {
          out.push({ ...patch, table: { ...patch.table, range } });
        }
        break;
      }

      case "updateTable": {
        if (!patch.patch.range) {
          out.push(patch);
          break;
        }
        const range = rebase_range(patch.patch.range, edit);
        const { columns } = patch.patch;
        if (range && (columns === undefined || columnCount(range) === columns.length)) {
          out.push({ ...patch, patch: { ...patch.patch, range } });
        }
        break;
      }

      case "setPivot":
        out.push({ ...patch, pivot: map_pivot(patch.pivot, patch.sheet) });
        break;

      case "setRowMeta":
      case "setSheetMeta":
      case "setValidationRule":
      case "setNamedRange": {
        const moved = settingsAfterEdit(patch, edit);
        if (moved) out.push(moved);
        break;
      }

      case "setNote":
      case "addMerge":
      case "removeMerge":
      case "setHyperlink":
      case "setProtectedRange":
      case "setSpillHolders": {
        const axis = edit.axis === "row" ? "row" : "column";
        const numbers = Uint32Array.from(lineEditNumbers(axis, formulaEdit(edit)));
        const moved = objectOperationAfterEdit(patch, edit.sheet, numbers);
        if (moved) out.push(moved);
        break;
      }

      default:
        out.push(patch);
    }
  }

  return out;
}

function rebase_addr(
  addr: CellAddress,
  sheet: SheetId,
  axis: "row" | "col",
  remap: (index: number) => number | null,
): CellAddress | null {
  if (addr.sheet !== sheet) return addr;

  const index = remap(axis === "row" ? addr.row : addr.col);
  if (index === null) return null;
  return axis === "row" ? { ...addr, row: index } : { ...addr, col: index };
}
