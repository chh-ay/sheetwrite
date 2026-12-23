// Inverse capture and the undo and redo stacks. `GridImpl` creates one per grid;
// `SheetwriteStore` creates one for a rollback.

import {
  atomicBatchLimits,
  isAtomicBatch,
  markAtomicBatch,
  splitOversizedBlocks,
} from "./atomic-batch.js";
import { axisChange, isSwap, placedAtEnds, yieldingRemovals } from "./axis-resize.js";
import { readBlockArraysOnce } from "./block-ingress.js";
import { chartTouchesSheet, cloneChartDefinition } from "./chart-definition.js";
import { findDashboardItem } from "./dashboard.js";
import {
  cloneColumnRef,
  cloneMeasure,
  cloneHierarchy,
  findCalculatedColumn,
  findHierarchy,
  cloneRelationship,
  findDateTable,
  findMeasure,
  findRelationship,
} from "./data-model.js";
import {
  type AdmittedTransactionResources,
  admitTransactionResources,
  DEFAULT_CALCULATION_SETTINGS,
  DEFAULT_TRANSACTION_RESOURCE_LIMITS,
  resolveTransactionResourceValidation,
  validateTransactionResources,
  withAdmittedTransactionResources,
} from "./document-protocol.js";
import { SheetwriteError } from "./errors.js";
import { type CapturedInverse, HistoryCells, type InversePart } from "./history-cells.js";
import { itemsOf, PeerItems, type StepItem } from "./history-items.js";
import {
  type HistoryAction,
  type HistoryDirection,
  type HistoryPart,
  type HistoryResourceStats,
  type HistoryStep,
  historyStepName,
  materializeHistoryAction,
  StepHistory,
  type StepNumber,
  type StepRefusal,
} from "./history.js";
import { cloneCellHyperlink } from "./hyperlink.js";
import { formulaNameKey } from "./name-key.js";
import { movedBlock, movedCellBounds } from "./operation-facts.js";
import { writtenCells } from "./others-cells.js";
import { clonePivot, planPivotEdit, pivotRewrites } from "./pivot.js";
import { cloneJsonValue } from "./plain-data.js";
import { removedSheetRestores } from "./removed-sheet.js";
import { renamedSheetRestores } from "./renamed-sheet.js";
import {
  encodeRestoreBlock,
  encodeMeasuredRestoreBlock,
  estimateRestoreBlockBytes,
} from "./restore-block.js";
import type { PermuteRowsOperation } from "./row-order.js";
import { cloneQuery, findQuery } from "./saved-query.js";
import { spareOthersCells } from "./spared-cells.js";
import { storeEngine } from "./store/engine-registry.js";
import type { MoveCellsOperation } from "./store/move-cells.js";
import { normalizedRange, rangesIntersect } from "./store/ranges.js";
import type { UnloadedIssue } from "./store/unloaded-cells.js";
import {
  type GridTransactionAdmissionDecision,
  setTransactionReplayRollback,
  takeTransactionReplayRollbackRequest,
} from "./transaction-admission.js";
import {
  type AppliedInverse,
  disposeParts,
  incompleteIssue,
  type InverseApplicationOptions,
  TransactionInverses,
  withoutKeptLines,
  withPurposeOf,
} from "./transaction-inverses.js";
import { preparedHistoryBlock, TransactionPreparation } from "./transaction-preparation.js";
import type { Column } from "./types/cell.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type {
  CommitReason,
  DocumentOp,
  MutationIssue,
  Sheet,
  SheetSnapshot,
} from "./types/document.js";
import type { Store } from "./types/store.js";
import type { WorkbookTablePatch } from "./types/table.js";
import type {
  ApplyTransactionResult,
  GridTransaction,
  RemoteOperationOptions,
  Transaction,
  TransactionApplicationOptions,
  TransactionResourceLimits,
} from "./types/transaction.js";

/** A spill with room can feed another one that then needs room too. */
const GROWTH_ROUNDS_MAX = 16;

export interface ReportedStep extends Pick<HistoryStep, "name" | "shortened"> {
  readonly direction: HistoryDirection;
  /** How many cells it left alone, because someone else has written them since. */
  readonly spared: number;
}

export interface DocumentControllerOptions {
  store: Store;
  readOnly: () => boolean;
  epoch: () => number;
  materializeVirtualColumns: (patches: DocumentOp[]) => DocumentOp[];
  /**
   * The rows and columns to add after `applied` so that each pivot it set and
   * every spill fits its sheet. Empty when all fit.
   */
  fitOutputs?: (applied: readonly DocumentOp[]) => DocumentOp[];
  onMutationRejected: (issues: MutationIssue[]) => void;
  onUnloadedRefused?: (issue: UnloadedIssue, reason: CommitReason) => void;
  /**
   * Called after an undo or redo applies, with the operations it applied and
   * the step: its direction and its name, such as "Paste".
   */
  onHistoryApplied: (patches: readonly DocumentOp[], step: ReportedStep) => void;
  transactionResourceLimits?: Readonly<TransactionResourceLimits>;
  admitTransaction?: (operations: readonly DocumentOp[]) => GridTransactionAdmissionDecision;
  /** Only engine-owned callbacks may preserve payload measurements by identity. */
  trustedResourceCallbacks?: true;
}

function refusal_of(issue: MutationIssue): StepRefusal {
  const reason = issue.message;
  if (is_too_large(issue)) return { reason, nextTry: "never-works" };
  return { reason, nextTry: issue.kind === "invalid-operation" ? "may-work" : "can-work" };
}

export class DocumentController {
  private readonly history = new StepHistory();
  /** The undo or redo that applies now. */
  private applying_history: {
    readonly step: HistoryStep;
    /** What leads back, when others wrote since the step was made. */
    way_back: HistoryAction | null;
  } | null = null;
  private readonly transaction_resource_limits: Readonly<TransactionResourceLimits>;

  constructor(private readonly options: DocumentControllerOptions) {
    this.transaction_resource_limits =
      options.transactionResourceLimits ?? DEFAULT_TRANSACTION_RESOURCE_LIMITS;
  }

  applyTransaction(transaction: GridTransaction): ApplyTransactionResult {
    return this.commit(transaction.patches, "api");
  }

  applyRemoteOperations(
    operations: readonly DocumentOp[],
    options: RemoteOperationOptions = {},
  ): ApplyTransactionResult {
    // A local commit after this one never joins the undo step before it.
    this.history.seal();
    const atomic = isAtomicBatch(operations);
    const limits = atomic
      ? atomicBatchLimits(this.transaction_resource_limits)
      : this.transaction_resource_limits;
    // Each setBlock's `values` and `styleIds` are read once into private
    // copies, which the measurement, the store and the change event all use.
    const owned =
      (Array.isArray(operations) ? readBlockArraysOnce(operations) : undefined) ?? operations;
    const resource_validation = validateTransactionResources(owned, limits);

    if (!resource_validation.ok) {
      return {
        status: "rejected",
        epoch: this.options.epoch(),
        issues: [resource_validation.issue],
      };
    }

    // The store receives a private copy of the caller's operations; the copy is
    // verified to hold the measured operations before its record is handed over.
    const patches = owned.slice();
    if (atomic) markAtomicBatch(patches);
    const admitted = admitTransactionResources(patches, limits, resource_validation, owned);

    const { sheets } = this.options.store.getWorkbook();
    const names_before = new Map(sheets.map(({ id, name }) => [id, name]));

    const capture_replay = takeTransactionReplayRollbackRequest(operations);
    const inverses = capture_replay ? this.inverses("rollback") : undefined;
    let outcome: ApplyTransactionResult;
    try {
      const transaction = withAdmittedTransactionResources({ patches }, admitted);
      outcome = this.apply_reading_inverses(
        transaction,
        {
          source: "remote",
          commitReason: options.commitReason ?? "api",
          localReplay: options.localReplay,
        },
        inverses,
      );
    } catch (error) {
      inverses?.dispose();
      throw error;
    }

    if (outcome.status === "applied" && inverses) {
      const inverse = inverses.take(outcome.transaction.patches);
      const moves = this.history_moves(
        outcome.transaction.patches,
        names_before,
        options.localReplay,
      );
      setTransactionReplayRollback(outcome.transaction, {
        commit: () => {
          for (const move of moves) move();
        },
        rollback: () => {
          if (!inverse) throw new Error("A replayed transaction has no inverse");
          this.rollback_replay(inverse);
        },
        dispose: () => disposeParts(inverse?.action ?? []),
      });
    } else {
      inverses?.dispose();
      // A replay rebases history in its `commit` callback, once every stored
      // record has applied. Any other applied transaction rebases it now.
      if (outcome.status === "applied") {
        for (const move of this.history_moves(
          outcome.transaction.patches,
          names_before,
          options.localReplay,
        ))
          move();
      }
    }

    return outcome;
  }

  /**
   * Commit `input` as one undoable transaction. `join`, the {@link historyJoin} taken right after the commit before it,
   * records this one in that commit's undo step instead of a step of its
   * own; anything between the two makes it a step of its own (see
   * `StepHistory.push`). Grid-internal: it is not reachable from
   * `applyTransaction`.
   */
  commit(
    input: DocumentOp[],
    reason: CommitReason,
    admitted?: AdmittedTransactionResources,
    join?: StepNumber | null,
  ): ApplyTransactionResult {
    const atomic = isAtomicBatch(input);
    const limits = atomic
      ? atomicBatchLimits(this.transaction_resource_limits)
      : this.transaction_resource_limits;
    const input_resources = resolveTransactionResourceValidation(input, limits, admitted);
    if (!input_resources.result.ok) return this.reject_resources(input_resources.result.issue);

    if (this.options.readOnly()) {
      return { status: "noop", epoch: this.options.epoch(), reason: "read-only" };
    }

    if (input.length === 0) {
      return { status: "noop", epoch: this.options.epoch(), reason: "empty" };
    }

    // Custom callbacks may mutate nested operations while retaining identity.
    // Grid's engine-owned materializer only returns the input when unchanged.
    let admitted_patches = this.options.trustedResourceCallbacks
      ? input_resources.admitted
      : undefined;
    const patches = this.options.materializeVirtualColumns(input);

    if (patches !== input) {
      if (atomic) markAtomicBatch(patches);
      const materialized_resources = resolveTransactionResourceValidation(patches, limits);
      if (!materialized_resources.result.ok) {
        return this.reject_resources(materialized_resources.result.issue);
      }

      admitted_patches = materialized_resources.admitted;
    }

    const unloaded = storeEngine(this.options.store)?.loads.refusal(patches);
    if (unloaded) return this.refuseUnloaded(unloaded, reason);

    const admission = this.options.admitTransaction?.(patches);
    if (admission && !admission.ok) {
      const issue = this.with_undo_note(admission.issue);
      this.options.onMutationRejected([issue]);
      return { status: "rejected", epoch: this.options.epoch(), issues: [issue] };
    }

    if (admission && (!this.options.trustedResourceCallbacks || admission.inspectedOperations)) {
      admitted_patches = undefined;
    }

    const reservation = admission?.reservation;

    if (this.applying_history) {
      // After others wrote, only what this step replaces now leads back to the same document.
      const replaced = this.applying_history.step.othersWrote ? this.inverses("undo") : undefined;
      let outcome: ApplyTransactionResult;

      try {
        outcome = this.store_apply(patches, reason, admitted_patches, replaced);
      } catch (error) {
        reservation?.cancel();
        replaced?.dispose();
        throw error;
      }

      reservation?.finish(outcome);
      if (outcome.status === "rejected") {
        this.options.onMutationRejected(outcome.issues.map((issue) => this.with_undo_note(issue)));
      }

      const opposite = outcome.status === "applied" && replaced?.take(outcome.transaction.patches);
      // Someone else's spill can need rows that this step took away.
      if (outcome.status === "applied") {
        disposeParts(this.grow_for_outputs(outcome.transaction.patches, reason).inverse ?? []);
      }

      if (!opposite) replaced?.dispose();
      else if (opposite.unread.length > 0) disposeParts(opposite.action);
      else this.applying_history.way_back = opposite.action;

      return outcome;
    }

    const inverses = this.inverses("undo");
    let outcome: ApplyTransactionResult;

    try {
      outcome = this.store_apply(patches, reason, admitted_patches, inverses);
    } catch (error) {
      reservation?.cancel();
      inverses.dispose();

      throw error;
    }

    reservation?.finish(outcome);

    if (outcome.status !== "applied") {
      inverses.dispose();

      if (outcome.status === "rejected") {
        this.options.onMutationRejected(outcome.issues);
        const unloaded = outcome.issues.find((issue) => issue.kind === "incomplete-data");
        if (unloaded) this.options.onUnloadedRefused?.(unloaded, reason);
      }

      return outcome;
    }

    if (outcome.rejections?.length) this.options.onMutationRejected(outcome.rejections);

    const applied = outcome.transaction.patches;
    const taken = inverses.take(applied);
    const grown = this.grow_for_outputs(applied, reason);

    // Earlier steps need this one undone first, which a missing inverse or a deleted sheet with
    // unread cells prevents.
    if (!taken || !grown.inverse || taken.unread.length > 0) {
      disposeParts(taken?.action ?? []);
      disposeParts(grown.inverse ?? []);
      this.history.clear();
      return outcome;
    }

    // The added rows go last: until the edit is back, its output is still in them.
    const inverse: HistoryAction = [...taken.action, ...grown.inverse];
    const recorded = grown.applied.length > 0 ? [...applied, ...grown.applied] : applied;
    this.history.push(inverse, recorded, historyStepName(reason, applied), join);

    return outcome;
  }

  get canUndo(): boolean {
    return this.history.canUndo;
  }

  get lastUndo(): StepNumber | null {
    return this.history.lastUndo;
  }

  get historyJoin(): StepNumber | null {
    return this.history.joinToken;
  }

  get canRedo(): boolean {
    return this.history.canRedo;
  }

  undo(): void {
    this.apply_step("undo");
  }

  redo(): void {
    this.apply_step("redo");
  }

  private apply_step(direction: HistoryDirection): void {
    const step = this.history.take(direction);
    if (!step) return;
    if (step.givenUp) return this.report_given_up(step, direction);

    try {
      const left = this.spare_others_cells(step, direction);
      if (!left) return;

      if (left.action.length === 0) {
        this.history.applied(left.spared ? [] : null, null);
        this.report_empty_step(left, direction);
        return;
      }

      this.apply_history_patches(left, direction);
    } catch (error) {
      this.history.failed();
      throw error;
    }
  }

  /**
   * The step without the cells that others wrote since. Null when it can't
   * leave them alone: the step then waits until the cell is empty.
   */
  private spare_others_cells(step: HistoryStep, direction: HistoryDirection): HistoryStep | null {
    if (!step.othersCells?.length) return step;

    const { store } = this.options;
    const {
      action,
      spared,
      blockedBy: blocked_by,
    } = spareOthersCells(store, step.action, step.othersCells);
    if (!blocked_by) return { ...step, action, spared };

    const done = direction === "undo" ? "undone" : "redone";
    const message = `"${step.name}" can't be ${done} while ${blocked_by} holds what someone else wrote.`;
    const issue: MutationIssue = {
      kind: "invalid-operation",
      severity: "error",
      operationIndex: 0,
      message,
    };

    const reported = this.with_undo_note(issue);
    this.history.refused(refusal_of(issue));
    this.options.onMutationRejected([reported]);
    return null;
  }

  /** Adds to the refusal of a step that it is given up with it. */
  private with_undo_note(issue: MutationIssue): MutationIssue {
    const after = this.history.afterRefusal(refusal_of(issue));
    if (after === "kept") return issue;

    const change =
      after === "given-up-with-steps-before" ? "This change and the ones before it" : "This change";
    const message = issue.message.replace(/\.$/u, "");
    return { ...issue, message: `${message}. ${change} can no longer be undone.` };
  }

  private report_given_up({ name }: HistoryStep, direction: HistoryDirection): void {
    const [done, others] = direction === "undo" ? ["undone", "before"] : ["redone", "after"];
    const message =
      `"${name}" can't be ${done}, because someone else moved the same cells. ` +
      `The changes ${others} it can't be ${done} either.`;

    this.options.onMutationRejected([
      { kind: "invalid-operation", severity: "error", operationIndex: 0, message },
    ]);
  }

  private report_empty_step(
    { name, shortened, spared = 0 }: HistoryStep,
    direction: HistoryDirection,
  ): void {
    this.options.onHistoryApplied([], { direction, name, shortened, spared });
  }

  getHistoryResourceStats(): HistoryResourceStats {
    return this.history.getResourceStats();
  }

  destroy(): void {
    this.history.dispose();
  }

  /**
   * Undo the step `join` names (see {@link historyJoin}) and leave nothing
   * to redo, as Excel's Cancel in "There's already data here" takes back the
   * pivot change it asked about. Does nothing once another step came after it.
   */
  revert(join: StepNumber): void {
    if (this.history.lastUndo !== join) return;
    this.undo();
    this.history.forgetUndone(join);
  }

  /** Collects what undoes a transaction while the store applies it. */
  inverses(purpose: "undo" | "rollback"): TransactionInverses {
    return new TransactionInverses((operations) => this.read_inverses(operations), purpose);
  }

  /** Undoes the operations that applied before the engine refused one. */
  rollBack(
    inverses: TransactionInverses,
    applied: readonly DocumentOp[],
    apply: (patches: DocumentOp[], unread: readonly Range[]) => void,
  ): void {
    const inverse = inverses.take(applied);
    if (!inverse) throw new Error("A refused transaction has no inverse");

    const { action, unread } = inverse;
    const preparation = new TransactionPreparation();
    try {
      apply(materializeHistoryAction(action, preparation), unread);
    } finally {
      preparation.dispose();
      disposeParts(action);
    }
  }

  private store_apply(
    patches: DocumentOp[],
    reason: CommitReason,
    admitted: AdmittedTransactionResources | undefined,
    inverses?: TransactionInverses,
  ): ApplyTransactionResult {
    const transaction = withAdmittedTransactionResources({ patches }, admitted);
    return this.apply_reading_inverses(transaction, { commitReason: reason }, inverses);
  }

  private apply_reading_inverses(
    transaction: Transaction,
    options: TransactionApplicationOptions,
    inverses: TransactionInverses | undefined,
  ): ApplyTransactionResult {
    const { store } = this.options;
    if (!inverses) return store.applyTransaction(transaction, options);
    if (storeEngine(store)) {
      const reading: InverseApplicationOptions = { ...options, inverses };
      return store.applyTransaction(transaction, reading);
    }
    // A store of the host's own calls nothing back, so it is read before the transaction.
    for (const [index, patch] of transaction.patches.entries()) inverses.before([patch], index);
    return store.applyTransaction(transaction, options);
  }

  /** In Excel a sheet has room for every pivot and spill, so it grows for them here after an edit. */
  private grow_for_outputs(
    applied: readonly DocumentOp[],
    reason: CommitReason,
  ): { inverse: HistoryAction | null; applied: readonly DocumentOp[] } {
    const inverse: HistoryPart[] = [];
    const grown: DocumentOp[] = [];
    for (let round = 0; round < GROWTH_ROUNDS_MAX; round++) {
      const growth = this.options.fitOutputs?.(applied) ?? [];
      if (growth.length === 0) break;

      const admission = this.options.admitTransaction?.(growth);
      if (admission && !admission.ok) break;

      const inverses = this.inverses("undo");
      let outcome: ApplyTransactionResult;
      try {
        outcome = this.store_apply(growth, reason, undefined, inverses);
      } catch (error) {
        admission?.reservation?.cancel();
        inverses.dispose();
        throw error;
      }

      admission?.reservation?.finish(outcome);
      if (outcome.status !== "applied") {
        inverses.dispose();
        break;
      }

      const { patches } = outcome.transaction;
      const taken = inverses.take(patches);
      grown.push(...patches);
      if (!taken) return { inverse: null, applied: grown };
      inverse.unshift(...taken.action);
    }

    return { inverse, applied: grown };
  }

  private read_inverses(operations: readonly DocumentOp[]): CapturedInverse[] {
    const { store } = this.options;
    const sets = operations.length > 1 ? operations.filter((patch) => patch.op === "set") : [];
    const sheet = sets[0]?.addr.sheet;
    if (sheet !== undefined && sets.every(({ addr }) => addr.sheet === sheet)) {
      const inverses = new HistoryCells(store).sets(sheet, sets);
      // Partly loaded sets are read one by one, which names the unread cells.
      if (inverses) return inverses.map((part) => ({ kind: "complete", parts: [part] }));
    }
    return operations.map((patch) => {
      const cells = new HistoryCells(store);
      return cells.inverse([...this.inverse_patch(patch, cells), ...this.pivot_restores(patch)]);
    });
  }

  private rollback_replay({ action, unread }: AppliedInverse): void {
    this.history.seal();
    const preparation = new TransactionPreparation();
    try {
      const patches = materializeHistoryAction(action, preparation);
      if (patches.length === 0) return;
      const fitted = this.fit_history_patches(patches, preparation);
      // Rollback is not a new local edit. It must bypass sync admission and
      // dirty-capacity checks, including while the pending queue is hydrating.
      const outcome = this.options.store.applyTransaction(
        withAdmittedTransactionResources({ patches: fitted.patches }, fitted.admitted),
        { source: "remote" },
      );
      if (outcome.status !== "applied") throw new Error("Durable replay rollback failed");
      storeEngine(this.options.store)?.forgetCells(unread);
    } finally {
      preparation.dispose();
    }
  }

  private inverse_patch(patch: DocumentOp, cells: HistoryCells): InversePart[] {
    // A transaction that adds rows can also write them, as a paste past the
    // sheet's end does. Those rows need no restore, because undoing the added
    // rows removes them, and they cannot be read before the transaction.
    if (
      patch.op === "setRange" ||
      patch.op === "setBlock" ||
      patch.op === "restoreBlock" ||
      patch.op === "setRangeStyle" ||
      patch.op === "clearRange"
    ) {
      const range = this.existing_rows(patch.range);
      if (range === null) return [];
      if (range !== patch.range) {
        const last = range.end.row - range.start.row;
        return this.inverse_patch(
          patch.op === "setRange"
            ? { ...patch, range, cells: patch.cells.filter((cell) => cell.rowOffset <= last) }
            : { ...patch, range },
          cells,
        );
      }
    }
    switch (patch.op) {
      case "set":
        return cells.cells(patch.addr.sheet, [patch.addr]);

      case "setRange":
        return cells.listed(patch);

      case "setBlock":
      case "restoreBlock":
      case "setRangeStyle":
      case "clearRange":
        return cells.range(patch.range);

      case "addRows":
        return [{ ...patch, op: "removeRows" }];

      case "removeRows": {
        const sheet = this.sheet_by_id(patch.sheet);
        const range =
          sheet && sheet.columns.length > 0
            ? {
                sheet: patch.sheet,
                start: { row: patch.at, col: 0 },
                end: { row: patch.at + patch.count - 1, col: sheet.columns.length - 1 },
              }
            : null;
        return [
          { ...patch, op: "addRows" },
          ...(range ? cells.range(range) : []),
          ...this.chart_restores(patch.sheet, { includeOwned: true }),
          ...this.auto_filter_restore(patch.sheet),
        ];
      }

      case "moveRows":
        return [
          {
            op: "moveRows",
            sheet: patch.sheet,
            from: patch.to,
            count: patch.count,
            to: patch.from,
          },
          ...this.lost_formulas(patch, cells),
          // A partly moved source range does not map back exactly.
          ...this.chart_restores(patch.sheet, { includeOwned: true }),
        ];

      case "permuteRows":
        return this.inverse_permutation(patch, cells);

      case "addColumns":
        return [
          {
            op: "removeColumns",
            sheet: patch.sheet,
            at: patch.at,
            count: patch.columns.length,
            ...(patch.atEnd ? { atEnd: true } : {}),
            ...(patch.automatic ? { automatic: true } : {}),
          },
        ];

      case "removeColumns": {
        const sheet = this.sheet_by_id(patch.sheet);
        const range =
          sheet && sheet.rowCount > 0
            ? {
                sheet: patch.sheet,
                start: { row: 0, col: patch.at },
                end: { row: sheet.rowCount - 1, col: patch.at + patch.count - 1 },
              }
            : null;

        return [
          {
            op: "addColumns",
            sheet: patch.sheet,
            at: patch.at,
            columns: this.snapshot_columns(patch.sheet, patch.at, patch.count),
            ...(patch.atEnd ? { atEnd: true } : {}),
            ...(patch.automatic ? { automatic: true } : {}),
          },
          ...(range ? cells.range(range) : []),
          ...this.chart_restores(patch.sheet, { includeOwned: true }),
          ...this.auto_filter_restore(patch.sheet),
        ];
      }

      case "moveColumns":
        return [
          {
            op: "moveColumns",
            sheet: patch.sheet,
            from: patch.to,
            count: patch.count,
            to: patch.from,
          },
          ...this.lost_formulas(patch, cells),
          // A partly moved source range does not map back exactly.
          ...this.chart_restores(patch.sheet, { includeOwned: true }),
        ];

      case "moveCells":
        return this.inverse_move_cells(patch, cells);

      case "setColumn": {
        const sheet = this.sheet_by_id(patch.sheet);
        const column = sheet?.columns[patch.col];
        return column
          ? [
              {
                op: "setColumn",
                sheet: patch.sheet,
                col: patch.col,
                patch: previous_column_patch(column, patch.patch),
              },
            ]
          : [];
      }

      case "setRowMeta": {
        const sheet = this.sheet_by_id(patch.sheet);
        if (!sheet) return [];
        const height = sheet.rowHeights?.get(patch.row);
        const hidden = sheet.hiddenRows?.has(patch.row) ?? false;
        return [
          {
            op: "setRowMeta",
            sheet: patch.sheet,
            row: patch.row,
            meta: height === undefined && !hidden ? null : { height, hidden },
          },
        ];
      }

      case "addMerge":
        return [
          { op: "removeMerge", sheet: patch.sheet, merge: patch.merge },
          ...cells.range({
            sheet: patch.sheet,
            start: { row: patch.merge.r0, col: patch.merge.c0 },
            end: { row: patch.merge.r1, col: patch.merge.c1 },
          }),
        ];

      case "removeMerge":
        return [{ op: "addMerge", sheet: patch.sheet, merge: patch.merge }];

      case "addSheet":
        return [{ op: "removeSheet", sheet: patch.sheet.id }];

      case "removeSheet": {
        const snapshot = this.sheet_snapshot(patch.sheet, cells);
        if (!snapshot) return [];
        // The snapshot carries the sheet's own charts; other sheets' charts need theirs back.
        return [
          { op: "addSheet", sheet: snapshot },
          ...this.snapshot_external_formulas(patch.sheet, cells),
          ...this.chart_restores(patch.sheet, { includeOwned: false }),
          ...removedSheetRestores(this.options.store.getWorkbook(), snapshot),
        ];
      }

      case "renameSheet": {
        const sheet = this.sheet_by_id(patch.sheet);
        if (!sheet) return [];
        const { sheets } = this.options.store.getWorkbook();
        return [
          { op: "renameSheet", sheet: patch.sheet, name: sheet.name },
          ...renamedSheetRestores(sheets, sheet.name, patch.name),
        ];
      }

      case "moveSheet": {
        const from = this.options.store
          .getWorkbook()
          .sheets.findIndex((sheet) => sheet.id === patch.sheet);
        if (from < 0) return [];
        // A move can rewrite the endpoints of 3-D references. Setting their
        // sources again after moving back restores the text exactly.
        return [
          { op: "moveSheet", sheet: patch.sheet, to: from },
          ...this.snapshot_span_formulas(cells),
        ];
      }

      case "setSheetVisibility": {
        const sheet = this.sheet_by_id(patch.sheet);
        return sheet
          ? [
              {
                op: "setSheetVisibility",
                sheet: patch.sheet,
                visibility: sheet.visibility ?? "visible",
              },
            ]
          : [];
      }

      case "addTable":
        return [
          {
            op: "removeTable",
            sheet: patch.table.range.sheet,
            tableId: patch.table.id,
          },
          ...this.auto_filter_restore(patch.table.range.sheet),
        ];

      case "updateTable": {
        const table = this.sheet_by_id(patch.sheet)?.tables?.find(
          (candidate) => candidate.id === patch.tableId,
        );
        if (!table) return [];
        const previous: WorkbookTablePatch = {};
        if (patch.patch.name !== undefined) previous.name = table.name;
        if (patch.patch.range !== undefined) previous.range = structuredClone(table.range);
        if (
          patch.patch.columns !== undefined ||
          patch.patch.autoFilter === null ||
          patch.patch.headerRow === false
        ) {
          previous.columns = structuredClone(table.columns);
        }
        if (patch.patch.headerRow !== undefined) previous.headerRow = table.headerRow;
        if (patch.patch.totalsRow !== undefined) previous.totalsRow = table.totalsRow;
        if (patch.patch.style !== undefined) {
          previous.style = table.style ? structuredClone(table.style) : null;
        }

        if (patch.patch.autoFilter !== undefined) {
          previous.autoFilter = structuredClone(table.autoFilter ?? null);
        }

        if (patch.patch.sortState !== undefined) {
          previous.sortState = structuredClone(table.sortState ?? null);
        }

        if (patch.patch.unsupportedFeatures !== undefined) {
          previous.unsupportedFeatures = structuredClone(table.unsupportedFeatures ?? []);
        }

        return [
          {
            op: "updateTable",
            sheet: patch.sheet,
            tableId: patch.tableId,
            patch: previous,
          },
        ];
      }

      case "removeTable": {
        const table = this.sheet_by_id(patch.sheet)?.tables?.find(
          (candidate) => candidate.id === patch.tableId,
        );
        return table ? [{ op: "addTable", table: structuredClone(table) }] : [];
      }

      case "setSheetMeta": {
        const sheet = this.sheet_by_id(patch.sheet);
        if (!sheet) return [];
        // A table put over the sheet's AutoFilter brings it back when the table goes.
        const { filters, autoFilter: auto_filter } = under_table(sheet) ? {} : patch.patch;

        return [
          {
            op: "setSheetMeta",
            sheet: patch.sheet,
            patch: {
              frozenRows:
                patch.patch.frozenRows === undefined ? undefined : (sheet.frozenRows ?? 0),
              frozenCols:
                patch.patch.frozenCols === undefined ? undefined : (sheet.frozenCols ?? 0),
              conditionalFormats:
                patch.patch.conditionalFormats === undefined
                  ? undefined
                  : structuredClone(sheet.conditionalFormats ?? []),
              rowGroups:
                patch.patch.rowGroups === undefined
                  ? undefined
                  : (sheet.rowGroups?.map((group) => ({ ...group })) ?? []),
              sortKeys:
                patch.patch.sortKeys === undefined
                  ? undefined
                  : (sheet.sortKeys?.map((key) => ({ ...key })) ?? []),
              filters:
                filters === undefined
                  ? undefined
                  : (sheet.filters?.map(([col, filter]) => [col, structuredClone(filter)]) ?? []),
              autoFilter:
                auto_filter === undefined
                  ? undefined
                  : sheet.autoFilter
                    ? structuredClone(sheet.autoFilter)
                    : null,
              tabColor: patch.patch.tabColor === undefined ? undefined : (sheet.tabColor ?? null),
            },
          },
        ];
      }

      case "setHyperlink":
      case "removeHyperlink": {
        const id = patch.op === "setHyperlink" ? patch.hyperlink.id : patch.id;
        const previous = this.sheet_by_id(patch.sheet)?.hyperlinks?.find(
          (entry) => entry.id === id,
        );
        return entry_inverse(
          previous,
          (hyperlink) => ({
            op: "setHyperlink",
            sheet: patch.sheet,
            hyperlink: cloneCellHyperlink(hyperlink),
          }),
          patch.op === "setHyperlink" ? { op: "removeHyperlink", sheet: patch.sheet, id } : null,
        );
      }

      case "setChart":
      case "removeChart": {
        const id = patch.op === "setChart" ? patch.chart.id : patch.id;
        const previous = this.sheet_by_id(patch.sheet)?.charts?.find((entry) => entry.id === id);
        return entry_inverse(
          previous,
          (chart) => ({ op: "setChart", sheet: patch.sheet, chart: cloneChartDefinition(chart) }),
          patch.op === "setChart" ? { op: "removeChart", sheet: patch.sheet, id } : null,
        );
      }

      case "addMedia":
        return [];

      case "setPicture":
      case "removePicture": {
        const id = patch.op === "setPicture" ? patch.picture.id : patch.id;
        const pictures = this.sheet_by_id(patch.sheet)?.pictures ?? [];
        const index = pictures.findIndex((entry) => entry.id === id);
        const previous = pictures[index];
        if (previous === undefined) {
          return patch.op === "setPicture" ? [{ op: "removePicture", sheet: patch.sheet, id }] : [];
        }
        const media = this.options.store
          .getWorkbook()
          .media?.find((entry) => entry.id === previous.media);
        return [
          ...(media ? [{ op: "addMedia" as const, media: { ...media } }] : []),
          { op: "setPicture", sheet: patch.sheet, picture: structuredClone(previous), index },
        ];
      }

      case "setSlicer":
      case "removeSlicer": {
        const id = patch.op === "setSlicer" ? patch.slicer.id : patch.id;
        const previous = this.sheet_by_id(patch.sheet)?.slicers?.find((entry) => entry.id === id);
        return entry_inverse(
          previous,
          (slicer) => ({ op: "setSlicer", sheet: patch.sheet, slicer: structuredClone(slicer) }),
          patch.op === "setSlicer" ? { op: "removeSlicer", sheet: patch.sheet, id } : null,
        );
      }

      case "setValidationRule":
      case "removeValidationRule": {
        const id = patch.op === "setValidationRule" ? patch.rule.id : patch.id;
        const previous = this.sheet_by_id(patch.sheet)?.validationRules?.find(
          (entry) => entry.id === id,
        );
        return entry_inverse(
          previous,
          (rule) => ({ op: "setValidationRule", sheet: patch.sheet, rule: structuredClone(rule) }),
          patch.op === "setValidationRule"
            ? { op: "removeValidationRule", sheet: patch.sheet, id }
            : null,
        );
      }

      case "setProtectedRange":
      case "removeProtectedRange": {
        const id = patch.op === "setProtectedRange" ? patch.protectedRange.id : patch.id;
        const previous = this.sheet_by_id(patch.sheet)?.protectedRanges?.find(
          (entry) => entry.id === id,
        );
        return entry_inverse(
          previous,
          (protected_range) => ({
            op: "setProtectedRange",
            sheet: patch.sheet,
            protectedRange: structuredClone(protected_range),
          }),
          patch.op === "setProtectedRange"
            ? { op: "removeProtectedRange", sheet: patch.sheet, id }
            : null,
        );
      }

      case "setSpillHolders": {
        const marks = this.sheet_by_id(patch.sheet)?.spillHolders ?? [];
        const cells = patch.cells.map(({ row, col }) => ({
          row,
          col,
          holds: marks.some((mark) => mark.row === row && mark.col === col),
        }));
        return [{ ...patch, cells }];
      }

      case "setNote": {
        const previous = this.sheet_by_id(patch.addr.sheet)?.notes?.find(
          (note) => note.addr.row === patch.addr.row && note.addr.col === patch.addr.col,
        );
        // Undo restores the note's visibility too: a removed note comes back
        // shown or hidden, and Show/Hide Note undoes.
        return [
          previous
            ? {
                op: "setNote",
                addr: { ...patch.addr },
                text: previous.text,
                visible: previous.visible === true,
              }
            : { op: "setNote", addr: { ...patch.addr }, text: null },
        ];
      }

      case "setNamedRange":
      case "removeNamedRange": {
        const { name, scope } = patch.op === "setNamedRange" ? patch.namedRange : patch;
        const previous = this.options.store
          .getWorkbook()
          .namedRanges?.find(
            (range) => formulaNameKey(range.name) === formulaNameKey(name) && range.scope === scope,
          );
        return entry_inverse(
          previous,
          (named_range) => ({ op: "setNamedRange", namedRange: { ...named_range } }),
          patch.op === "setNamedRange" ? { op: "removeNamedRange", name, scope } : null,
        );
      }

      case "setExternalLinks":
        return [
          {
            op: "setExternalLinks",
            links: cloneJsonValue(this.options.store.getWorkbook().externalLinks ?? []),
          },
        ];

      case "setCalculation": {
        // Absent settings are the defaults, which undo must restore explicitly.
        const previous =
          this.options.store.getWorkbook().calculation ?? DEFAULT_CALCULATION_SETTINGS;
        return [{ op: "setCalculation", calculation: { ...previous } }];
      }

      case "setMeasure":
      case "removeMeasure": {
        const id = patch.op === "setMeasure" ? patch.measure.id : patch.id;
        const previous = findMeasure(this.options.store.getWorkbook().dataModel, id);
        return entry_inverse(
          previous,
          (measure) => ({ op: "setMeasure", measure: cloneMeasure(measure) }),
          patch.op === "setMeasure" ? { op: "removeMeasure", id } : null,
        );
      }

      case "setDateTable":
      case "removeDateTable": {
        const table = patch.op === "setDateTable" ? patch.dateTable.table : patch.table;
        const previous = findDateTable(this.options.store.getWorkbook().dataModel, table);
        return entry_inverse(
          previous,
          (date_table) => ({ op: "setDateTable", dateTable: cloneColumnRef(date_table) }),
          patch.op === "setDateTable" ? { op: "removeDateTable", table } : null,
        );
      }

      case "setCalculatedColumn":
      case "removeCalculatedColumn": {
        const id = patch.op === "setCalculatedColumn" ? patch.column.id : patch.id;
        const previous = findCalculatedColumn(this.options.store.getWorkbook().dataModel, id);
        return entry_inverse(
          previous,
          (column) => ({ op: "setCalculatedColumn", column: cloneMeasure(column) }),
          patch.op === "setCalculatedColumn" ? { op: "removeCalculatedColumn", id } : null,
        );
      }

      case "setHierarchy":
      case "removeHierarchy": {
        const id = patch.op === "setHierarchy" ? patch.hierarchy.id : patch.id;
        const previous = findHierarchy(this.options.store.getWorkbook().dataModel, id);
        return entry_inverse(
          previous,
          (hierarchy) => ({ op: "setHierarchy", hierarchy: cloneHierarchy(hierarchy) }),
          patch.op === "setHierarchy" ? { op: "removeHierarchy", id } : null,
        );
      }

      case "setRelationship":
      case "removeRelationship": {
        const id = patch.op === "setRelationship" ? patch.relationship.id : patch.id;
        const previous = findRelationship(this.options.store.getWorkbook().dataModel, id);
        return entry_inverse(
          previous,
          (relationship) => ({
            op: "setRelationship",
            relationship: cloneRelationship(relationship),
          }),
          patch.op === "setRelationship" ? { op: "removeRelationship", id } : null,
        );
      }

      case "setQuery":
      case "removeQuery": {
        const id = patch.op === "setQuery" ? patch.query.id : patch.id;
        const previous = findQuery(this.options.store.getWorkbook().queries, id);
        return entry_inverse(
          previous,
          (query) => ({ op: "setQuery", query: cloneQuery(query) }),
          patch.op === "setQuery" ? { op: "removeQuery", id } : null,
        );
      }

      case "setPivot":
      case "removePivot": {
        const sheet = this.sheet_by_id(patch.sheet);
        if (!sheet) return [];

        const id = patch.op === "setPivot" ? patch.pivot.id : patch.id;
        const previous = sheet.pivots?.find((pivot) => pivot.id === id);
        return entry_inverse(
          previous,
          (pivot) => ({ op: "setPivot", sheet: patch.sheet, pivot: clonePivot(pivot) }),
          patch.op === "setPivot" ? { op: "removePivot", sheet: patch.sheet, id } : null,
        );
      }

      case "setDashboardItem":
      case "removeDashboardItem": {
        const id = patch.op === "setDashboardItem" ? patch.item.id : patch.id;
        const previous = findDashboardItem(this.sheet_by_id(patch.sheet), id);
        if (previous) {
          return [{ op: "setDashboardItem", sheet: patch.sheet, item: structuredClone(previous) }];
        }
        return patch.op === "setDashboardItem"
          ? [{ op: "removeDashboardItem", sheet: patch.sheet, id }]
          : [];
      }
    }
  }

  /** They follow the structural inverse, so that anchors and sources are back in bounds. */
  private pivot_restores(patch: DocumentOp): DocumentOp[] {
    const sheets = this.options.store.getWorkbook().sheets;
    const plan = planPivotEdit(patch, sheets);
    if (!plan) return [];
    return pivotRewrites(sheets, plan).map((rewrite) => ({
      op: "setPivot",
      sheet: rewrite.owner,
      pivot: clonePivot(rewrite.before),
    }));
  }

  private snapshot_columns(sheet_id: SheetId, at: number, count: number): Column[] {
    const sheet = this.sheet_by_id(sheet_id);
    if (!sheet) return [];
    return sheet.columns.slice(at, at + count).map((column) => ({ ...column }));
  }

  /** A formula that lost a reference to `#REF!` cannot be adjusted back, so its cell is captured. */
  private inverse_permutation(patch: PermuteRowsOperation, cells: HistoryCells): DocumentOp[] {
    const engine = storeEngine(this.options.store);
    const reverse = engine?.invertedPermutation(patch);
    if (!engine || !reverse) return [];

    const losses = engine.permuteRowsLosses(patch);
    return [reverse, ...cells.cells(patch.range.sheet, losses)];
  }

  /**
   * Formulas that lost a reference, or a row or column at the edge of a range, and do not get it back
   * from the move back. The store gives everything around the cells once the move has applied.
   */
  private lost_formulas(
    patch: Extract<DocumentOp, { op: "moveRows" | "moveColumns" | "moveCells" }>,
    cells: HistoryCells,
  ): InversePart[] {
    const lost = storeEngine(this.options.store)?.moveLosses(patch);
    if (!lost) return [];

    return [
      ...lost.names.map((name): DocumentOp => ({ op: "setNamedRange", namedRange: { ...name } })),
      ...lost.cells.flatMap((addr) => cells.cells(addr.sheet, [addr])),
    ];
  }

  /**
   * The move back, then the cells it cannot restore: those the block landed on. The store says
   * which notes, links, merges and rules come back.
   */
  private inverse_move_cells(patch: MoveCellsOperation, cells: HistoryCells): InversePart[] {
    const from = normalizedRange(patch.range);
    const to = movedBlock(patch);

    return [
      { ...patch, range: to, to: { sheet: from.sheet, ...from.start } },
      ...movedCellBounds(patch)
        .reverse()
        .flatMap((block) => cells.range(block)),
      ...this.lost_formulas(patch, cells),
    ];
  }

  private auto_filter_restore(sheet_id: SheetId): DocumentOp[] {
    const sheet = this.sheet_by_id(sheet_id);
    if (!sheet?.autoFilter) return [];

    return [
      {
        op: "setSheetMeta",
        sheet: sheet_id,
        patch: {
          autoFilter: structuredClone(sheet.autoFilter),
          filters: sheet.filters?.map(([col, filter]) => [col, structuredClone(filter)]) ?? [],
        },
      },
    ];
  }

  /** `includeOwned: false` skips the objects anchored on `sheet`, which its snapshot carries. */
  private chart_restores(
    sheet: SheetId,
    { includeOwned: include_owned }: { includeOwned: boolean },
  ): readonly DocumentOp[] {
    const restores: DocumentOp[] = [];
    for (const owner of this.options.store.getWorkbook().sheets) {
      if (!include_owned && owner.id === sheet) continue;
      for (const chart of owner.charts ?? []) {
        if (chartTouchesSheet(chart, owner.id, sheet)) {
          restores.push({ op: "setChart", sheet: owner.id, chart: cloneChartDefinition(chart) });
        }
      }
      if (owner.id !== sheet) continue;
      for (const slicer of owner.slicers ?? []) {
        restores.push({ op: "setSlicer", sheet, slicer: structuredClone(slicer) });
      }
      for (const [index, picture] of (owner.pictures ?? []).entries()) {
        restores.push({ op: "setPicture", sheet, picture: structuredClone(picture), index });
      }
    }
    return restores;
  }

  snapshotSheet(id: SheetId): SheetSnapshot | UnloadedIssue | null {
    const cells = new HistoryCells(this.options.store);
    const snapshot = this.sheet_snapshot(id, cells);
    return incompleteIssue(cells.inverse([]), 0) ?? snapshot;
  }

  private sheet_snapshot(id: SheetId, history: HistoryCells): SheetSnapshot | null {
    const sheet = this.sheet_by_id(id);
    if (!sheet) return null;

    const cells = history.sheet(sheet);
    const row_meta: Array<[number, { height?: number; hidden?: boolean }]> = [];
    const rows = new Set([
      ...(sheet.rowHeights?.keys() ?? []),
      ...(sheet.hiddenRows?.values() ?? []),
    ]);
    for (const row of [...rows].sort((left, right) => left - right)) {
      row_meta.push([
        row,
        {
          height: sheet.rowHeights?.get(row),
          hidden: sheet.hiddenRows?.has(row) || undefined,
        },
      ]);
    }

    return {
      id: sheet.id,
      name: sheet.name,
      visibility: sheet.visibility,
      tabColor: sheet.tabColor,
      order: this.options.store.getWorkbook().sheets.findIndex((candidate) => candidate.id === id),
      rowCount: sheet.rowCount,
      columns: sheet.columns.map((column) => ({ ...column })),
      frozenRows: sheet.frozenRows,
      frozenCols: sheet.frozenCols,
      activeCell: sheet.activeCell && { ...sheet.activeCell },
      zoom: sheet.zoom,
      rightToLeft: sheet.rightToLeft,
      split: structuredClone(sheet.split),
      rowMeta: row_meta,
      merges: sheet.merges?.map((candidate) => ({ ...candidate })),
      conditionalFormats: sheet.conditionalFormats?.map((rule) => ({ ...rule })),
      hyperlinks: sheet.hyperlinks?.map(cloneCellHyperlink),
      validationRules: structuredClone(sheet.validationRules),
      protectedRanges: structuredClone(sheet.protectedRanges),
      notes: structuredClone(sheet.notes),
      sortKeys: structuredClone(sheet.sortKeys),
      sortState: structuredClone(sheet.sortState),
      filters: structuredClone(sheet.filters),
      autoFilter: structuredClone(sheet.autoFilter),
      rowGroups: sheet.rowGroups?.map((group) => ({ ...group })),
      tables: structuredClone(sheet.tables),
      charts: sheet.charts?.map(cloneChartDefinition),
      pivots: sheet.pivots?.map(clonePivot),
      slicers: structuredClone(sheet.slicers),
      pictures: structuredClone(sheet.pictures),
      cells:
        cells.length === 0
          ? []
          : [
              {
                startRow: 0,
                startCol: 0,
                rowCount: sheet.rowCount,
                colCount: sheet.columns.length,
                cells,
              },
            ],
    };
  }

  private snapshot_external_formulas(removed_sheet: SheetId, cells: HistoryCells): DocumentOp[] {
    const { store } = this.options;
    const engine = storeEngine(store);
    const patches: DocumentOp[] = [];
    for (const sheet of store.getWorkbook().sheets) {
      if (sheet.id === removed_sheet) continue;
      if (engine) {
        const sources = engine.captureSheetSources(sheet.id);
        const addresses = Array.from(sources?.formulaOffsets ?? [], (offset) => ({
          row: Math.floor(offset / sheet.columns.length),
          col: offset % sheet.columns.length,
        }));
        patches.push(...cells.cells(sheet.id, addresses));
      } else {
        for (let row = 0; row < sheet.rowCount; row++) {
          for (let col = 0; col < sheet.columns.length; col++) {
            const addr = { sheet: sheet.id, row, col };
            if (store.getFormula(addr)) patches.push(...cells.cells(sheet.id, [addr]));
          }
        }
      }

      for (const hyperlink of sheet.hyperlinks ?? []) {
        if (
          hyperlink.target.kind === "internal" &&
          hyperlink.target.range.sheet === removed_sheet
        ) {
          patches.push({
            op: "setHyperlink",
            sheet: sheet.id,
            hyperlink: cloneCellHyperlink(hyperlink),
          });
        }
      }
    }

    return patches;
  }

  private snapshot_span_formulas(cells: HistoryCells): DocumentOp[] {
    const engine = storeEngine(this.options.store);
    if (!engine) return [];
    return this.options.store
      .getWorkbook()
      .sheets.flatMap(({ id }) => cells.cells(id, engine.sheetSpanFormulaCells(id)));
  }

  /** What moves the steps past a peer's edits; a deleted anchor falls back inside the sheet as it stood after its own edit. */
  private history_moves(
    patches: readonly DocumentOp[],
    names_before: ReadonlyMap<SheetId, string>,
    /** The user's own edits, applied again after a reload. */
    is_own_replay = false,
  ): (() => void)[] {
    const extents = new Map<SheetId, { row: number; col: number }>();
    for (const patch of patches) {
      const edit = axisChange(patch);
      if (!edit) continue;

      let extent = extents.get(edit.sheet);
      if (!extent) {
        const sheet = this.sheet_by_id(edit.sheet);
        extent = { row: sheet?.rowCount ?? 0, col: sheet?.columns.length ?? 0 };
        extents.set(edit.sheet, extent);
      }
      if (!isSwap(edit)) extent[edit.axis] -= edit.delta;
    }

    const names = new Map(names_before);
    const moves: (() => void)[] = [];

    let items: StepItem[] = [];
    // Items that a peer wrote between two other edits go through the steps together.
    const keep_items = (): void => {
      if (items.length === 0) return;

      const written = new PeerItems(items);
      moves.push(() => this.history.keepPeerItems(written));
      items = [];
    };

    let cells: Range[] = [];
    const keep_cells = (): void => {
      if (cells.length === 0) return;

      const written = cells;
      moves.push(() => this.history.keepOthersCells(written));
      cells = [];
    };

    for (const patch of patches) {
      const range = is_own_replay ? null : writtenCells(patch);
      if (range) cells.push(range);

      const written = itemsOf(patch);
      if (written.length > 0) {
        items.push(...written);
        continue;
      }

      if (patch.op === "renameSheet") {
        keep_items();
        const { sheet, name } = patch;
        const before = names.get(sheet) ?? name;
        names.set(sheet, name);
        moves.push(() => this.history.renameSheet(sheet, before, name));
        continue;
      }

      const edit = axisChange(patch);
      const extent = edit && extents.get(edit.sheet);
      if (!edit || !extent) continue;

      keep_items();
      keep_cells();
      if (!isSwap(edit)) extent[edit.axis] += edit.delta;
      const lines = extent[edit.axis];
      const name = names.get(edit.sheet) ?? "";
      moves.push(() => this.history.rebaseAxis(edit, lines, name));
    }

    keep_items();
    keep_cells();
    if (!is_own_replay) moves.push(() => this.history.othersWrote());
    return moves;
  }

  private apply_history_patches(step: HistoryStep, reason: HistoryDirection): void {
    const applying = { step, way_back: null as HistoryAction | null };
    this.applying_history = applying;
    let outcome: ApplyTransactionResult;
    let patches: DocumentOp[];
    const preparation = new TransactionPreparation();
    try {
      const placed = placedAtEnds(
        materializeHistoryAction(step.action, preparation),
        (id, axis) => {
          const sheet = this.sheet_by_id(id);
          return axis === "row" ? sheet?.rowCount : sheet?.columns.length;
        },
      );
      patches = reason === "undo" ? yieldingRemovals(placed) : placed;
      if (patches.length === 0) return this.history.failed();

      const fitted = this.fit_history_patches(patches, preparation);
      outcome = this.commit(fitted.patches, reason, fitted.admitted);
    } finally {
      preparation.dispose();
      this.applying_history = null;
    }

    if (outcome.status !== "applied") {
      const issue = outcome.status === "rejected" ? outcome.issues[0] : undefined;
      if (issue) this.history.refused(refusal_of(issue));
      else this.history.failed();
      return;
    }

    const way_back = applying.way_back && withPurposeOf(step.action, applying.way_back);
    const left = withoutKeptLines(step.action, patches, outcome.transaction.patches);
    this.history.applied(left ?? (step.spared ? step.action : null), way_back);
    this.options.onHistoryApplied(outcome.transaction.patches, {
      direction: reason,
      name: step.name,
      shortened: step.shortened,
      spared: step.spared ?? 0,
    });
  }

  /** A restore can be larger than its edit: past the limits it becomes an atomic batch of `restoreBlock` pieces. */
  private fit_history_patches(
    patches: DocumentOp[],
    preparation: TransactionPreparation,
  ): {
    patches: DocumentOp[];
    admitted?: AdmittedTransactionResources;
  } {
    const limits = this.transaction_resource_limits;
    const encoded_bytes = preparation.measure(patches);
    const resources =
      patches.length <= limits.maxOperations && encoded_bytes <= limits.maxEncodedBytes
        ? { ok: true as const, operationCount: patches.length, encodedBytes: encoded_bytes }
        : {
            ok: false as const,
            issue: {
              kind: "resource-limit" as const,
              severity: "error" as const,
              resource:
                patches.length > limits.maxOperations
                  ? ("operations" as const)
                  : ("encoded-bytes" as const),
              actual: patches.length > limits.maxOperations ? patches.length : encoded_bytes,
              max:
                patches.length > limits.maxOperations
                  ? limits.maxOperations
                  : limits.maxEncodedBytes,
              message: "History restore exceeds the transaction resource limits",
            },
          };

    if (resources.ok) {
      return { patches, admitted: admitTransactionResources(patches, limits, resources) };
    }

    if (resources.issue.kind !== "resource-limit") return { patches };
    if (resources.issue.resource === "encoded-bytes" && this.compact_restore_may_fit(patches)) {
      const compact = patches.map((patch) => {
        if (patch.op !== "setBlock") return patch;
        try {
          const measured = preparedHistoryBlock(patch.block);
          const operation = measured
            ? encodeMeasuredRestoreBlock(patch.range, patch.block, measured.blockBytes)
            : encodeRestoreBlock(patch.range, patch.block);
          preparation.seed(operation, patch.block);
          return operation;
        } catch (error) {
          // A block above the restore block caps stays a candidate for splitting.
          const above_cap =
            error instanceof RangeError ||
            (error instanceof SheetwriteError && error.code === "resource-limit");
          if (!above_cap) throw error;
          return patch;
        }
      });

      const compact_resources = validateTransactionResources(compact, limits);
      if (compact_resources.ok) {
        return {
          patches: compact,
          admitted: admitTransactionResources(compact, limits, compact_resources),
        };
      }
    }

    const split = splitOversizedBlocks(patches, limits);
    if (!split) return { patches };
    const batch = markAtomicBatch(split.operations);
    const batch_limits = atomicBatchLimits(limits);
    const fits_batch =
      batch.length <= batch_limits.maxOperations &&
      split.encodedBytes <= batch_limits.maxEncodedBytes;
    return {
      patches: batch,
      ...(fits_batch
        ? {
            admitted: admitTransactionResources(batch, batch_limits, {
              operationCount: batch.length,
              encodedBytes: split.encodedBytes,
            }),
          }
        : {}),
    };
  }

  private compact_restore_may_fit(patches: readonly DocumentOp[]): boolean {
    let estimate = 0;
    for (const patch of patches) {
      if (patch.op === "setBlock") estimate += estimateRestoreBlockBytes(patch.block);
    }
    return estimate <= this.transaction_resource_limits.maxEncodedBytes;
  }

  /** Undo and redo have no caller to read the result, so they report it through `mutation-rejected`. */
  private reject_resources(refusal: MutationIssue): ApplyTransactionResult {
    const issue = this.with_undo_note(refusal);
    if (this.applying_history) this.options.onMutationRejected([issue]);
    return { status: "rejected", epoch: this.options.epoch(), issues: [issue] };
  }

  refuseUnloaded(issue: UnloadedIssue, reason: CommitReason): ApplyTransactionResult {
    this.options.onMutationRejected([issue]);
    this.options.onUnloadedRefused?.(issue, reason);
    return { status: "rejected", epoch: this.options.epoch(), issues: [issue] };
  }

  private sheet_by_id(id: SheetId): Sheet | null {
    return this.options.store.getWorkbook().sheets.find((sheet) => sheet.id === id) ?? null;
  }

  /** `range` cut to the rows its sheet has now; null when it starts past them. */
  private existing_rows(range: Range): Range | null {
    const row_count = this.sheet_by_id(range.sheet)?.rowCount;
    if (row_count === undefined || range.start.row > range.end.row || range.end.row < row_count) {
      return range;
    }
    if (range.start.row >= row_count) return null;
    return { ...range, end: { row: row_count - 1, col: range.end.col } };
  }
}

function under_table({ autoFilter: auto_filter, tables }: Sheet): boolean {
  return (
    auto_filter !== undefined &&
    (tables ?? []).some(({ range }) => rangesIntersect(range, auto_filter.range))
  );
}

/** Whether an operation passes a limit that stays the same, so that it is refused every time. */
function is_too_large(issue: MutationIssue): boolean {
  return (
    issue.kind === "resource-limit" &&
    (issue.resource === "operations" ||
      issue.resource === "encoded-bytes" ||
      issue.resource === "batch-versions")
  );
}

function previous_column_patch(column: Column, changed: Partial<Column>): Partial<Column> {
  const previous: Partial<Column> = {};
  for (const key of Object.keys(changed) as Array<keyof Column>) {
    Reflect.set(previous, key, column[key]);
  }
  return previous;
}

function entry_inverse<T>(
  previous: T | undefined,
  restore: (entry: T) => DocumentOp,
  remove_added: DocumentOp | null,
): DocumentOp[] {
  if (previous !== undefined) return [restore(previous)];

  return remove_added ? [remove_added] : [];
}
