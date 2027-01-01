// `SheetwriteStore`, the public store: the one place a transaction is admitted,
// applied and announced. It checks resources and the mutation policy, hands the
// operations to its data engine (store/data-engine.ts), bumps the epoch and
// emits the change to its listeners. Its states: live and disposed. Hosts create
// it directly or through `createGrid`; the grid, its controllers and the
// panels read and write through it.

import { atomicBatchLimits, isAtomicBatch } from "./atomic-batch.js";
import { readBlockArraysOnce } from "./block-ingress.js";
import { chartSourceRanges } from "./chart-definition.js";
import { dashboardFields } from "./dashboard.js";
import {
  cloneColumnRef,
  cloneMeasure,
  cloneHierarchy,
  cloneRelationship,
  cloneRelationships,
  findMeasure,
  findModelTable,
} from "./data-model.js";
import { DISPOSE } from "./dispose.js";
import { DocumentController } from "./document-controller.js";
import {
  assertWorkbookAllocationLimits,
  isEngineBuiltTransaction,
  resolveTransactionResourceLimits,
  resolveTransactionResourceValidation,
  SnapshotResourceError,
  takeAdmittedTransactionResources,
  type TransactionResourceValidationResult,
  validateDocumentOperationShape,
} from "./document-protocol.js";
import { isAllocationFailure, noRoomError } from "./engine-room.js";
import {
  engineFailedError,
  engineGeneration,
  forgetTrap,
  getEngine,
  isEngineFault,
  isEngineTrap,
  loadEngine,
  stopEngine,
  stopStore,
} from "./engine.js";
import { SheetwriteError } from "./errors.js";
import { DEFAULT_DISTINCT_VALUES_LIMIT } from "./grid-constants.js";
import { releaseOwnedArrays } from "./json-bytes.js";
import { patchSheetId } from "./operation-facts.js";
import { PageTurns } from "./page-turns.js";
import {
  clonePivots,
  PIVOT_FIELD_NAME_EXISTS,
  pivotOwner,
  pivotValueNameClash,
  withoutSavedOutput,
} from "./pivot.js";
import { cellAddresses, searchStore } from "./scan-cells.js";
import {
  applySheetLifecycleOperation,
  createSheetLifecycleState,
  isSheetLifecycleOperation,
  type SheetLifecycleState,
} from "./sheet-lifecycle.js";
import type { CheckedSnapshot } from "./snapshot-check.js";
import { filledCellsMax, openingLimits, type SnapshotResourceLimits } from "./snapshot-limits.js";
import {
  type CompactRangeHistory,
  IncompleteDataError,
  type RangeMutationAllocationStats,
  StoreDataEngine,
  type SheetwriteStoreOptions as StoreDataEngineOptions,
} from "./store/data-engine.js";
import {
  type FamilyWatcher,
  forgetEngineFamilies,
  watchEngineFamilies,
} from "./store/engine-family-watchers.js";
import {
  exchangeStoreEngines,
  forgetLiveStoreEngine,
  registerHostCallerRecalculation,
  registerStoreEngine,
} from "./store/engine-registry.js";
import { cellsToFill, expectFilledCells } from "./store/filled-cells.js";
import { copyOfPage, KeptDocument, weightOf } from "./store/kept-document.js";
import { requestMissingCode } from "./store/missing-code.js";
import { StoreMutationPolicy } from "./store/mutation-policy.js";
import { assertRoomToOpen, openingFailure } from "./store/opening.js";
import { slop_workbook_with_getters } from "./store/own-workbook.slop.js";
import { addRowGroup, collapseRowGroup, removeRowGroup } from "./store/ranges.js";
import { type SheetDimensions, SheetGrowth } from "./store/sheet-growth.js";
import { checkSavedSnapshot, freezeXlsxSource, workbookOf } from "./store/snapshot-codec.js";
import type { StoredTableHost, StoredTableLoader } from "./store/stored-tables.js";
import {
  clearViewPatch,
  columnFilterPatch,
  rowVisibilityPatches,
  viewSortPatch,
} from "./store/view-patches.js";
import { withoutStaleXlsxGraphs } from "./store/xlsx-graphs.js";
import {
  setTransactionStorageRevision,
  transactionStorageRevision,
} from "./transaction-admission.js";
import type { InverseApplicationOptions, TransactionInverses } from "./transaction-inverses.js";
import { TransactionPreparation } from "./transaction-preparation.js";
import { appliedTransaction, rollbackPrefix, takeBackApplied } from "./transaction-rollback.js";
import type { CellScalar, Column, ColumnFilter } from "./types/cell.js";
import type { CellAddress, Range, SheetId } from "./types/coordinates.js";
import type { Dashboard, DashboardItem } from "./types/dashboard.js";
import type {
  CalculatedColumn,
  Measure,
  MeasureStatus,
  ModelHierarchy,
  RelationshipStatus,
  StoredTableStatus,
  TableColumnRef,
  TableRelationship,
} from "./types/data-model.js";
import type { AggregateOp, ColumnarData, DataColumnTypes, DataSourcePage } from "./types/data.js";
import type {
  CommitReason,
  DocumentOp,
  MutationIssue,
  MutationPolicyMode,
  ProtectionResolver,
  RowGroup,
  SheetLifecycleIssueCode,
  SheetSnapshot,
  SortKey,
  Workbook,
  WorkbookSnapshot,
} from "./types/document.js";
import type { PivotDefinition, PivotResultView, PivotSourceField } from "./types/pivot.js";
import type {
  CellLoadState,
  ClipboardWindowView,
  PagedStoreStats,
  QueryCapability,
  ResolvedCell,
  Store,
  TransientResourcePeak,
  VisibleWindowView,
} from "./types/store.js";
import type {
  ApplyTransactionResult,
  ChangeEvent,
  Transaction,
  TransactionApplicationOptions,
  TransactionResourceLimits,
} from "./types/transaction.js";
import { admitStoreXlsxSource, replaceStoreXlsxSource } from "./xlsx-source.js";

export type { CompactRangeHistory, RangeMutationAllocationStats };
export { IncompleteDataError };

/** Rows `cellValues` reads per engine call: few calls, and an early stop reads little. */
const CELL_VALUES_ROWS = 4_096;

/** The storage revisions of undo and redo start here; the engine calls it `NEEDS_NO_ROOM`. */
const HISTORY_REVISION = 1n << 63n;

/** Copies that a change interrupted before one is made without a pause. */
const LOST_COPIES_MAX = 30;

/** Storage layout plus snapshot and transaction resource ceilings for one store. */
export interface SheetwriteStoreOptions extends StoreDataEngineOptions {
  /** Overrides canonical snapshot/workbook allocation ceilings before construction. */
  snapshotResourceLimits?: Partial<SnapshotResourceLimits>;
  /** Overrides inclusive operation-count and encoded-byte ceilings for every transaction. */
  transactionResourceLimits?: Partial<TransactionResourceLimits>;
}

type ChangeListener = (event: ChangeEvent) => void;
/** The message of each sheet lifecycle issue code. */
export const SHEET_LIFECYCLE_MESSAGES: Readonly<Record<SheetLifecycleIssueCode, string>> = {
  blank: "Sheet name cannot be blank",
  "too-long": "Sheet name exceeds 31 UTF-16 code units",
  "forbidden-character": "Sheet name contains a forbidden character",
  "edge-apostrophe": "Sheet name cannot begin or end with an apostrophe",
  reserved: "History is a reserved sheet name",
  duplicate: "Sheet name duplicates another sheet case-insensitively",
  "duplicate-sheet-id": "Sheet ID already exists",
  "sheet-not-found": "Sheet does not exist",
  "invalid-sheet": "Sheet snapshot is invalid",
  "invalid-position": "Sheet position is out of bounds",
  "last-visible-sheet": "Workbook must retain at least one visible sheet",
};

/** A local transaction after the mutation policy, with the issues it reported. */
interface LocalPolicyOutcome {
  readonly tx: Transaction;
  readonly warnings: MutationIssue[];
  readonly rejections: MutationIssue[];
}

/**
 * The workbook store: every transaction, protection check and change event goes through it.
 *
 * @example
 * ```ts
 * import { initSheetwrite, SheetwriteStore, type Workbook } from "@sheetwrite/core";
 *
 * async function total(workbook: Workbook) {
 *   await initSheetwrite();
 *   const store = new SheetwriteStore(workbook);
 *   try {
 *     return store.aggregate(workbook.activeSheet, 0, "sum");
 *   } finally {
 *     store.dispose();
 *   }
 * }
 * ```
 * @see Store.aggregate
 * @see createGrid
 */
export class SheetwriteStore implements Store {
  private data_engine: StoreDataEngine;
  private rollback_document: DocumentController | undefined;

  /**
   * Every store call reaches the engine through here, so one check refuses
   * all of them while a host function from `@sheetwrite/core/functions` runs.
   */
  private get engine(): StoreDataEngine {
    this.data_engine.hostFunctions?.assertIdle();
    return this.data_engine;
  }

  private readonly listeners = new Set<ChangeListener>();
  private epoch = 0;
  private detailed_change_capture = false;
  private protection_resolver: ProtectionResolver | undefined;
  private mutation_policy: MutationPolicyMode;
  private policy: StoreMutationPolicy;
  private readonly transaction_resource_limits: Readonly<TransactionResourceLimits>;
  /** Document limits a snapshot of this store must meet; row and column inserts are held to them. */
  private readonly snapshot_resource_limits: Readonly<SnapshotResourceLimits>;
  /** The most filled cells that this person's edits may take the workbook to. */
  private readonly filled_cells_max: number;
  private document_id?: string;
  private document_version?: number;
  /** Engine generation of its cells; a different current value means the instance stopped. */
  private generation = engineGeneration();
  /** Set when an edit could be neither finished nor taken back. */
  private failure: SheetwriteError | null = null;
  /** From which a new engine makes this workbook again; null until {@link keepDocument}. */
  private kept: KeptDocument<StoreDataEngine> | null = null;
  /** Loaded pages and columns, which `epoch` doesn't count. */
  private load_count = 0;
  /** How often the data source confirmed a save. */
  private confirmation_count = 0;
  /** How often the document changed while it was copied, one time after the other. */
  private lost_copies = 0;
  /** Whether the engine stopped and the cells aren't back yet. */
  private is_waiting = false;
  /** The last restart, and the epoch at which the engine had stopped. */
  private restarted: {
    readonly at: number;
    readonly leftOut: Promise<readonly Transaction[]>;
  } | null = null;
  /** This person's change that is being made; still there when the engine stopped during it. */
  private unfinished: Transaction | null = null;
  /** Held by this store alone; {@link watchEngineFamilies} holds it weakly. */
  private readonly family_watcher: FamilyWatcher = (mask) =>
    this.recalculate_engine(() => this.data_engine.recalculateFamilies(mask));
  /** Reads the rows of the workbook's stored tables into the engine; made for the first workbook that has them. */
  private stored_tables: StoredTableLoader | undefined;

  /** Creates a store for `workbook`, filled from `data` when given; too large a workbook throws. */
  constructor(
    private workbook: Workbook,
    data?: ColumnarData,
    private readonly options: SheetwriteStoreOptions = {},
  ) {
    workbook = slop_workbook_with_getters(workbook);
    this.workbook = workbook;
    // Frozen once here so exported snapshots share the payloads instead of copying them.
    if (workbook.xlsxSource) workbook.xlsxSource = freezeXlsxSource(workbook.xlsxSource);
    this.transaction_resource_limits = resolveTransactionResourceLimits(
      options.transactionResourceLimits,
    );
    const storage = options.storage ?? "dense";
    // Validates every override, and gives the limits it checked.
    this.snapshot_resource_limits = assertWorkbookAllocationLimits(workbook, {
      storage,
      resourceLimits: openingLimits(options.snapshotResourceLimits),
    });

    const max = filledCellsMax(this.snapshot_resource_limits);
    // With a data source, the store holds only the cells in view.
    this.filled_cells_max = storage === "paged" ? Infinity : max;
    const filled_cells = cellsToFill(workbook, data);
    const is_above_max = filled_cells > this.filled_cells_max;
    // Columns of data are new to the workbook, like an edit; a saved document has its cells already.
    if (is_above_max && (data || filled_cells > this.snapshot_resource_limits.maxFilledCells)) {
      throw new SnapshotResourceError("maxFilledCells", max, filled_cells);
    }

    try {
      this.data_engine = new StoreDataEngine(workbook, data, options);
    } catch (error) {
      if (error instanceof SheetwriteError || !isAllocationFailure(error)) throw error;
      throw noRoomError("snapshot-allocate", error);
    }

    this.policy = new StoreMutationPolicy(
      this.engine.sheets,
      (sheet) => this.engine.pivotOutputs(sheet),
      () => this.engine.validationReads,
      (pivot) => this.pivot_refusal(pivot),
    );
    this.protection_resolver = options.protectionResolver;
    this.mutation_policy = options.mutationPolicy ?? "atomic";
    registerStoreEngine(this, this.engine, this.generation);
    registerHostCallerRecalculation(this, (names) =>
      this.recalculate_engine(() => this.data_engine.recalculateHostCallers(names)),
    );
    watchEngineFamilies(this.family_watcher);
    // Loading a workbook can call functions of families not loaded yet.
    requestMissingCode(this.workbook.sheets);
  }

  /**
   * Creates a store from a saved snapshot, validating it first; an invalid one throws.
   * Whatever `exportSnapshot` gave opens again: a size limit applies only when
   * `snapshotResourceLimits` sets it, and a snapshot that the memory has no room for
   * throws before anything changes.
   * A defined name the engine refuses throws too (`invalid-snapshot`, with the name in
   * `context.name`) rather than being dropped, so a host's own data is never lost
   * silently. XLSX import drops such names with a warning before the snapshot gets here.
   */
  static fromSnapshot(input: unknown, options: SheetwriteStoreOptions = {}): SheetwriteStore {
    resolveTransactionResourceLimits(options.transactionResourceLimits);
    const saved = checkSavedSnapshot(input, {
      storage: options.storage ?? "dense",
      resourceLimits: openingLimits(options.snapshotResourceLimits),
    });
    // File > Open checked the room for its cells before it read them.
    if (!saved.cells) assertRoomToOpen(saved, () => SheetwriteStore.open(saved, options).dispose());
    const store = SheetwriteStore.open(saved, options);
    const filled_cells = cellsToFill(store.workbook, undefined);
    if (filled_cells > store.filled_cells_max) {
      store.data_engine.loadProblems.openedAboveLimit(filled_cells, store.filled_cells_max);
    }
    return store;
  }

  private static open(
    { snapshot, cells }: CheckedSnapshot,
    options: SheetwriteStoreOptions,
  ): SheetwriteStore {
    let store: SheetwriteStore | undefined;
    try {
      const workbook = workbookOf(snapshot);
      expectFilledCells(workbook, snapshot, cells);
      store = new SheetwriteStore(workbook, undefined, options);
      store.document_id = snapshot.documentId;
      store.document_version = snapshot.version;
      store.epoch = snapshot.version ?? 0;
      store.engine.hydrateSnapshot(snapshot, cells);
      if (workbook.xlsxSource) {
        const admitted = admitStoreXlsxSource(store, {
          ...snapshot,
          workbook: { ...snapshot.workbook, xlsxSource: workbook.xlsxSource },
        });
        workbook.xlsxSource = admitted ? freezeXlsxSource(admitted) : undefined;
      }
      store.load_stored_tables();
      return store;
    } catch (error) {
      cells?.cells.dispose();
      if (store && isEngineTrap(error)) {
        // A trap (in practice an allocation abort) leaves the cell store borrowed. Disposing it
        // would replace this error, and a memory release must not migrate it.
        forgetLiveStoreEngine(store);
      } else {
        store?.dispose();
      }

      if (isEngineFault(error)) throw stopEngine(error, engineGeneration());
      // The document was too large; the engine goes on with the others.
      forgetTrap();
      throw openingFailure(error);
    }
  }

  /**
   * Keeps the document outside the engine from now on, so that {@link restart}
   * loses nothing. Call it again when `isKeptOutdated`, which starts the list of
   * changes anew. It needs the engine family `memory`, and works in short turns.
   * When something changes between two of them, it gives up, and what was kept
   * before stays. After many such times in a row it takes one long turn, so
   * that the changes since don't fill the memory.
   *
   * @internal
   */
  async keepDocument(): Promise<void> {
    this.assert_engine_running();
    const { moment } = this;
    const turns = new PageTurns();
    const in_one_turn = this.lost_copies >= LOST_COPIES_MAX;
    const pieces: Uint8Array<ArrayBuffer>[] = [];

    try {
      const snapshot = this.engine.documentWithoutCells(this.document_id, this.document_version);
      const handles = this.engine.sheets.copyHandles();
      const known = this.engine.loads.copyKnown();
      for (;;) {
        const piece = this.engine.cellsPiece(pieces.length);
        if (!piece) break;

        pieces.push(piece);
        if (in_one_turn || !turns.isOver) continue;
        await turns.pause();
        const runs = this.generation === engineGeneration() && !this.data_engine.isDisposed;
        if (runs && this.moment === moment) continue;

        this.lost_copies += 1;
        return;
      }
      this.lost_copies = 0;
      this.kept = new KeptDocument(snapshot, handles, known, new Blob(pieces), this.load_count);
    } catch (error) {
      throw this.stop_on_trap(error);
    }

    await this.kept.pack();
  }

  /** Another number after everything that changes what the engine holds. */
  private get moment(): number {
    return this.epoch + this.load_count + this.confirmation_count;
  }

  /** @internal */
  get isKept(): boolean {
    return this.kept !== null;
  }

  /** @internal */
  get isKeptOutdated(): boolean {
    return this.kept?.isOutdated === true;
  }

  /**
   * After the engine stopped, until {@link restart} has the cells again: reads answer that nothing
   * is loaded. Edits and exports stay refused.
   *
   * @internal
   */
  answerNotLoaded(): void {
    if (this.is_waiting || this.generation === engineGeneration()) return;
    this.is_waiting = true;
    this.data_engine.answerNotLoaded();
  }

  /** @internal Every change since the document was kept; still there when the engine stopped. */
  get changesSinceKept(): readonly Transaction[] {
    return this.kept?.changes ?? [];
  }

  /** @internal Another number after every change and every restart. */
  get currentEpoch(): number {
    return this.epoch;
  }

  /** @internal This person's change during which the engine stopped, or null when it did something else. */
  get stoppedChange(): Transaction | null {
    return this.unfinished;
  }

  /**
   * Makes the workbook again in the running engine after its own one stopped.
   * Gives the changes that aren't in it: none, or, when one of them can't be
   * made again, that one and all after it. Those can't be made without it,
   * because they may name cells by where it put them.
   *
   * Every grid on this store asks for it, with the epoch at which the engine
   * stopped; they share one new workbook.
   *
   * @internal
   */
  restart(stopped_at: number): Promise<readonly Transaction[]> {
    if (this.restarted?.at !== stopped_at) {
      this.restarted = { at: stopped_at, leftOut: this.start_again() };
    }
    return this.restarted.leftOut;
  }

  private async start_again(): Promise<readonly Transaction[]> {
    const { kept } = this;
    if (!kept) throw engineFailedError();

    const cells = await kept.cellBytes();
    let reason: unknown;
    for (let end = kept.changes.length; ;) {
      await loadEngine();
      const made = this.made_again(kept, cells, end);
      if (!(made instanceof SheetwriteStore)) {
        end = made.end;
        reason ??= made.reason;
        continue;
      }

      // A change that was made once can be made again, so this is a mistake of ours.
      if (reason !== undefined) reportError(reason);
      this.failure = null;
      this.unfinished = null;
      this.is_waiting = false;
      this.exchange_with(made);
      return kept.cut(end);
    }
  }

  /** A store with the first `end` changes, or where one of them can't be made again, and why. */
  private made_again(
    kept: KeptDocument<StoreDataEngine>,
    cells: Uint8Array,
    end: number,
  ): SheetwriteStore | { readonly end: number; readonly reason: unknown } {
    const { snapshot, changes, steps } = kept;
    const store = new SheetwriteStore(workbookOf(snapshot), undefined, this.options);
    store.document_id = snapshot.documentId;
    store.document_version = snapshot.version;
    store.data_engine.restoreCells(cells, kept, this.data_engine);
    store.load_stored_tables();

    let step = 0;
    let has_step_stopped = false;
    // A step that fails costs only itself, so it leaves the list.
    const make_steps_until = (made: number): void => {
      while (step < steps.length && steps[step]!.after <= made) {
        try {
          steps[step]!.make(store.engine);
          step += 1;
        } catch (cause) {
          const error = store.stop_on_trap(cause);
          steps.splice(step, 1);
          // After a change that is left out, it can name a sheet that only that one had made.
          if (made <= end) reportError(error);
          has_step_stopped = store.generation !== engineGeneration();
          if (has_step_stopped) throw error;
        }
      }
    };
    let index = 0;
    try {
      for (; index < end; index++) {
        const change = changes[index]!;
        const is_from_others = kept.others.has(change);
        make_steps_until(index);
        // A cut or a sort of rows that came after the copy would move blank cells now.
        // That can happen without a mistake of ours, so it has no reason to report.
        if (!is_from_others && store.engine.loads.refusal(change.patches)) {
          store.dispose();
          return { end: index, reason: undefined };
        }
        store.make_again(change, is_from_others);
      }
      make_steps_until(end);
      // Those after a change that is left out can be of one before it.
      make_steps_until(Infinity);
    } catch (reason) {
      if (store.generation === engineGeneration()) store.dispose();
      else forgetLiveStoreEngine(store);
      return has_step_stopped ? { end, reason: undefined } : { end: index, reason };
    }
    // A save of the changes that were left out can still arrive, and mustn't confirm a newer edit.
    const last = changes.findLast((change) => transactionStorageRevision(change));
    if (last) store.data_engine.repeatRevision(transactionStorageRevision(last)! + 1n);
    return store;
  }

  /** The change keeps its storage revision, by which the data source confirms it. */
  private make_again(change: Transaction, is_from_others: boolean): void {
    const revision = transactionStorageRevision(change);
    if (revision) this.data_engine.repeatRevision(revision);
    const result = this.applyTransaction(
      { patches: change.patches },
      {
        source: "remote",
        localReplay: !is_from_others,
        // Undo and redo have a bit in their revision, for which the reason decides.
        commitReason: revision && revision >= HISTORY_REVISION ? "undo" : undefined,
      },
    );
    if (result.status === "applied") return;
    throw new Error("Sheetwrite: a restart can't make a change again", { cause: result });
  }

  /** Replace only after a separate store has validated and hydrated every sheet. */
  replaceSnapshot(snapshot: WorkbookSnapshot): void {
    this.assert_engine_running();

    this.takeOver(
      SheetwriteStore.fromSnapshot(snapshot, {
        protectionResolver: this.protection_resolver,
        mutationPolicy: this.mutation_policy,
        transactionResourceLimits: this.transaction_resource_limits,
        snapshotResourceLimits: this.snapshot_resource_limits,
        onDataProblem: this.data_engine.loadProblems.tell,
      }),
    );
  }

  /**
   * Holds the workbook of `filled` from now on, with this store's own policies,
   * listeners and host functions. `filled` gets the previous workbook in
   * exchange and is disposed, so whoever still has it can't reach the new one.
   */
  takeOver(filled: SheetwriteStore): void {
    this.assert_engine_running();
    filled.assert_engine_running();
    this.exchange_with(filled);
    this.kept = null;
  }

  /** As {@link takeOver}; the engine of this store may have stopped. */
  private exchange_with(filled: SheetwriteStore): void {
    const previous = this.engine;
    exchangeStoreEngines(this, filled);
    this.data_engine = filled.data_engine;
    filled.data_engine = previous;
    [this.generation, filled.generation] = [filled.generation, this.generation];

    const previous_workbook = this.workbook;
    this.workbook = filled.workbook;
    filled.workbook = previous_workbook;

    this.document_id = filled.document_id;
    this.document_version = filled.document_version;
    this.epoch += 1;
    this.policy = new StoreMutationPolicy(
      this.engine.sheets,
      (sheet) => this.engine.pivotOutputs(sheet),
      () => this.engine.validationReads,
      (pivot) => this.pivot_refusal(pivot),
    );
    replaceStoreXlsxSource(this, filled);
    // `this` now recalculates the filled store's engine and takes its stored rows.
    forgetEngineFamilies(filled.family_watcher);

    this.stored_tables = filled.stored_tables?.rehost(this.stored_table_host());
    this.data_engine.storedRowsLost = () => this.load_stored_tables();
    if (this.stored_tables === undefined) this.load_stored_tables();

    try {
      this.data_engine.takeHostFunctions(previous);
    } catch (error) {
      throw this.stop_on_trap(error);
    }

    forgetLiveStoreEngine(filled);
    filled.dispose();
  }

  setProtectionResolver(
    resolver: ProtectionResolver | undefined,
    mode: MutationPolicyMode = this.mutation_policy,
  ): void {
    this.protection_resolver = resolver;
    this.mutation_policy = mode;
  }

  /** Excel refuses a value field named like one of the pivot's source fields. */
  private pivot_refusal(pivot: PivotDefinition): string | undefined {
    const names = this.engine.pivotSourceFieldNames(pivot);
    return pivotValueNameClash(pivot, names) >= 0 ? PIVOT_FIELD_NAME_EXISTS : undefined;
  }

  /** Clones of the pivot definitions on `sheet`, or on every sheet; readable without the engine. */
  getPivots(sheet?: SheetId): PivotDefinition[] {
    return clonePivots(this.engine.getWorkbook().sheets, sheet);
  }

  /**
   * Insert or replace a pivot. `sheet` defaults to the sheet that holds the
   * pivot's ID, then to the active sheet. The pivot's `savedOutput` is
   * removed: saved values do not match a definition the caller changed.
   */
  setPivot(pivot: PivotDefinition, sheet?: SheetId): ApplyTransactionResult {
    const sheets = this.engine.getWorkbook().sheets;
    const owner =
      sheet ?? pivotOwner(sheets, pivot.id)?.id ?? this.engine.getWorkbook().activeSheet;
    return this.applyTransaction(
      { patches: [{ op: "setPivot", sheet: owner, pivot: withoutSavedOutput(pivot) }] },
      "api",
    );
  }

  /** Remove a pivot; `sheet` defaults to the sheet that holds it. */
  removePivot(id: string, sheet?: SheetId): ApplyTransactionResult {
    const owner = sheet ?? pivotOwner(this.engine.getWorkbook().sheets, id)?.id;
    if (owner === undefined) return { status: "noop", epoch: this.epoch, reason: "out-of-bounds" };
    return this.applyTransaction({ patches: [{ op: "removePivot", sheet: owner, id }] }, "api");
  }

  /** Source fields of one pivot; empty for an unknown pivot or until the engine's pivot family loads. */
  getPivotFields(sheet: SheetId, id: string): PivotSourceField[] {
    return this.engine.getPivotFields(sheet, id);
  }

  /**
   * Plain-JSON output of one pivot: `unavailable` until the engine's pivot
   * family loads. Null when `sheet` holds no pivot with `id`.
   */
  getPivotResult(sheet: SheetId, id: string): PivotResultView | null {
    return this.engine.getPivotResult(sheet, id);
  }

  /** Clones of the workbook's table relationships; readable without the engine. */
  getRelationships(): TableRelationship[] {
    return cloneRelationships(this.engine.getWorkbook().dataModel);
  }

  /**
   * Whether the keys of the relationship with `id` resolve, checked now from
   * the cell values; `unavailable` for an unknown ID and until the engine's
   * pivot family loads.
   */
  getRelationshipStatus(id: string): RelationshipStatus {
    return this.engine.getRelationshipStatus(id);
  }

  /**
   * Insert a relationship, or replace the one with its ID. Both columns must
   * exist, at most one relationship may join two tables, and relationships
   * must not form a cycle; otherwise the result is a no-op.
   */
  setRelationship(relationship: TableRelationship): ApplyTransactionResult {
    return this.applyTransaction(
      { patches: [{ op: "setRelationship", relationship: cloneRelationship(relationship) }] },
      "api",
    );
  }

  /** Remove the relationship with `id`. */
  removeRelationship(id: string): ApplyTransactionResult {
    return this.applyTransaction({ patches: [{ op: "removeRelationship", id }] }, "api");
  }

  /** Detached copies of the workbook's saved measures. */
  getMeasures(): Measure[] {
    return (this.engine.getWorkbook().dataModel?.measures ?? []).map(cloneMeasure);
  }

  /** Save or replace a model measure. */
  setMeasure(measure: Measure): ApplyTransactionResult {
    return this.applyTransaction(
      { patches: [{ op: "setMeasure", measure: cloneMeasure(measure) }] },
      "api",
    );
  }

  /** A copy of the items of the dashboard `sheet`, or `null` when it is not a dashboard. */
  getDashboard(sheet: SheetId): Dashboard | null {
    const owner = this.engine.sheets.find(sheet);
    return owner ? (dashboardFields(owner).dashboard ?? null) : null;
  }

  /**
   * Insert an item on the dashboard `sheet`, or replace the one with its ID.
   * Items stay inside the 12 columns and do not overlap; otherwise the result
   * is a no-op.
   */
  setDashboardItem(sheet: SheetId, item: DashboardItem): ApplyTransactionResult {
    return this.applyTransaction(
      { patches: [{ op: "setDashboardItem", sheet, item: structuredClone(item) }] },
      "api",
    );
  }

  /** Remove a saved measure, retaining pivot references for undo. */
  removeMeasure(id: string): ApplyTransactionResult {
    return this.applyTransaction({ patches: [{ op: "removeMeasure", id }] }, "api");
  }

  /**
   * Mark a table as a date table with its date column, as Excel's Mark as
   * Date Table, replacing the table's mark: a filter on that column replaces
   * every filter on the table. The column must exist; otherwise the result
   * is a no-op.
   */
  setDateTable(dateTable: TableColumnRef): ApplyTransactionResult {
    return this.applyTransaction(
      { patches: [{ op: "setDateTable", dateTable: cloneColumnRef(dateTable) }] },
      "api",
    );
  }

  /** Remove the date table mark of the table with ID `table`. */
  removeDateTable(table: string): ApplyTransactionResult {
    return this.applyTransaction({ patches: [{ op: "removeDateTable", table }] }, "api");
  }

  /** Detached copies of the data model's calculated columns. */
  getCalculatedColumns(): CalculatedColumn[] {
    return (this.engine.getWorkbook().dataModel?.calculatedColumns ?? []).map(cloneMeasure);
  }

  /**
   * Save or replace a calculated column of the data model: a DAX formula
   * computed for each row of its table, read as `Table[Name]`. Its name must
   * be new among its table's columns and the measures; otherwise the result
   * is a no-op. Renaming one renames it in the formulas that name it.
   */
  setCalculatedColumn(column: CalculatedColumn): ApplyTransactionResult {
    return this.applyTransaction(
      { patches: [{ op: "setCalculatedColumn", column: cloneMeasure(column) }] },
      "api",
    );
  }

  /** Remove the calculated column with `id`. */
  removeCalculatedColumn(id: string): ApplyTransactionResult {
    return this.applyTransaction({ patches: [{ op: "removeCalculatedColumn", id }] }, "api");
  }

  /** Detached copies of the data model's hierarchies. */
  getHierarchies(): ModelHierarchy[] {
    return (this.engine.getWorkbook().dataModel?.hierarchies ?? []).map(cloneHierarchy);
  }

  /**
   * Save or replace a hierarchy of a model table: some of its columns in
   * order, outermost first, which a pivot's field list shows under the
   * table. Every level must be a column of the table, and its name new
   * among the table's hierarchies and columns; otherwise the result is a
   * no-op.
   */
  setHierarchy(hierarchy: ModelHierarchy): ApplyTransactionResult {
    return this.applyTransaction(
      { patches: [{ op: "setHierarchy", hierarchy: cloneHierarchy(hierarchy) }] },
      "api",
    );
  }

  /** Remove the hierarchy with `id`. */
  removeHierarchy(id: string): ApplyTransactionResult {
    return this.applyTransaction({ patches: [{ op: "removeHierarchy", id }] }, "api");
  }

  /**
   * Checks a measure from the saved model: its home table, then its DAX
   * syntax once the engine's pivot family has loaded. References are
   * checked where the measure is calculated, so pivot cells show those.
   */
  getMeasureStatus(id: string): MeasureStatus {
    const workbook = this.engine.getWorkbook();
    const measure = findMeasure(workbook.dataModel, id);
    if (!measure) return { status: "unavailable" };
    if (!findModelTable(workbook.sheets, workbook.dataModel, measure.table)) {
      return { status: "missingTable" };
    }
    if (getEngine().checkDaxSyntax(measure.formula) === false) return { status: "syntax" };
    return { status: "ok" };
  }

  /** Remove the item with `id` from the dashboard `sheet`. */
  removeDashboardItem(sheet: SheetId, id: string): ApplyTransactionResult {
    return this.applyTransaction({ patches: [{ op: "removeDashboardItem", sheet, id }] }, "api");
  }

  /** Allocation counters of range edits, for tests and benchmarks. */
  getRangeMutationAllocationStats(): RangeMutationAllocationStats {
    return this.engine.getRangeMutationAllocationStats();
  }

  /** Sets the range-edit allocation counters back to zero. */
  resetRangeMutationAllocationStats(): void {
    this.engine.resetRangeMutationAllocationStats();
  }

  /** The largest temporary formula-matrix memory seen since the last reset. */
  getFormulaMatrixResourcePeak(): TransientResourcePeak {
    return this.engine.getFormulaMatrixResourcePeak();
  }

  /** Starts a new peak measurement for `getFormulaMatrixResourcePeak`. */
  resetFormulaMatrixResourcePeak(): void {
    this.engine.resetFormulaMatrixResourcePeak();
  }

  /** `true` when the sheet stores its cells in pages loaded from a data source. */
  isPaged(sheet: SheetId): boolean {
    return this.engine.isPaged(sheet);
  }

  /** Memory and load figures of a paged data-source sheet. */
  getPagedStats(sheet: SheetId): PagedStoreStats {
    return this.engine.getPagedStats(sheet);
  }

  queryCapability(sheet: SheetId): QueryCapability {
    return this.engine.queryCapability(sheet);
  }

  getCellLoadState(addr: CellAddress): CellLoadState {
    return this.engine.getCellLoadState(addr);
  }

  /** `true` when every row from `startRow` up to `endRow` (not included) is loaded for the given columns. */
  areColumnsFullyLoaded(
    sheet: SheetId,
    startRow: number,
    endRow: number,
    columns: readonly number[],
  ): boolean {
    return this.engine.areColumnsFullyLoaded(sheet, startRow, endRow, columns);
  }

  /** `true` when every cell of `input` is loaded from the data source. */
  isRangeFullyLoaded(input: Range): boolean {
    return this.engine.isRangeFullyLoaded(input);
  }

  /**
   * Copies one range for undo; the caller must dispose the copy when it is
   * dropped. `null` when the range is outside its sheet. Throws
   * {@link IncompleteDataError} when the datasource has not delivered all of it.
   */
  captureRangeHistory(input: Range): CompactRangeHistory | null {
    const unread: Range[] = [];
    const captured = this.engine.captureRangeHistory(input, unread);
    if (unread.length > 0) {
      captured?.dispose();
      throw new IncompleteDataError(input.sheet, this.engine.loads.incompleteQuery(input.sheet));
    }
    return captured;
  }

  /** The workbook model: its sheets, columns and metadata, without cell values. */
  getWorkbook(): Workbook {
    return this.engine.getWorkbook();
  }

  getCell(addr: CellAddress): ResolvedCell {
    return this.engine.getCell(addr);
  }

  getFormula(addr: CellAddress): string | null {
    return this.engine.getFormula(addr);
  }

  /** Owning dynamic-array formula cell, or null when `addr` is not spilled. */
  getSpillAnchor(addr: CellAddress): CellAddress | null {
    return this.engine.getSpillAnchor(addr);
  }

  circularReferences(): readonly (readonly CellAddress[])[] {
    return this.engine.circularReferences();
  }

  recalculateVolatile(now = new Date()): void {
    this.assert_engine_running();
    const kept_now = new Date(now);
    try {
      this.engine.recomputeVolatile(now);
    } catch (error) {
      throw this.stop_on_trap(error);
    }
    this.kept?.setClock((engine) => engine.recomputeVolatile(kept_now));

    this.epoch += 1;
    const event: ChangeEvent = {
      transaction: { patches: [] },
      changes: [],
      commitReason: "api",
      source: "local",
      epoch: this.epoch,
    };
    this.engine.captureChartRecalculation(event.epoch);
    for (const listener of this.listeners) listener(event);
  }

  /**
   * Runs a recalculation that no transaction started: formulas that waited on
   * an engine family, or on async host function results. A stopped or
   * disposed store skips it.
   */
  private recalculate_engine(recalculate: () => void): void {
    if (this.generation !== engineGeneration() || this.data_engine.isDisposed) return;
    try {
      recalculate();
    } catch (error) {
      throw this.stop_on_trap(error);
    }
    this.notify_engine_results();
  }

  /** Tells listeners that engine results changed without a transaction. */
  private notify_engine_results(): void {
    this.epoch += 1;
    const event: ChangeEvent = {
      transaction: { patches: [] },
      changes: [],
      commitReason: "api",
      source: "local",
      epoch: this.epoch,
    };
    this.data_engine.captureChartRecalculation(event.epoch);
    for (const listener of this.listeners) listener(event);
  }

  /**
   * Whether stored table `id`'s rows are in the engine; undefined for an ID
   * the data model does not list.
   */
  getStoredTableStatus(id: string): StoredTableStatus | undefined {
    if (this.stored_tables) return this.stored_tables.status(id);
    const listed = this.workbook.dataModel?.storedTables?.some((table) => table.id === id);
    return listed ? { status: "loading" } : undefined;
  }

  /** What the stored table loader reads and calls on this store. */
  private stored_table_host(): StoredTableHost {
    return {
      disposed: () => this.generation !== engineGeneration() || this.data_engine.isDisposed,
      deliver: (send) => this.data_engine.sendWaitingPivots(send),
      changed: () => this.notify_engine_results(),
    };
  }

  /** Starts reading the rows of the workbook's stored tables from its kept model part. */
  private load_stored_tables(): void {
    const { data_engine: engine, workbook } = this;
    engine.storedRowsLost = () => this.load_stored_tables();
    if (this.stored_tables) {
      engine.modelRowsRead = this.stored_tables.load(workbook.dataModel, workbook.xlsxSource);
      return;
    }
    if (!workbook.dataModel?.storedTables?.length) return;
    // A failed load stays a rejected promise for the host's unhandled-rejection path.
    engine.modelRowsRead = import("./store/stored-tables.js").then(({ StoredTableLoader }) => {
      const host = this.stored_table_host();
      if (host.disposed()) return;
      this.stored_tables ??= new StoredTableLoader(host);
      return this.stored_tables.load(this.workbook.dataModel, this.workbook.xlsxSource);
    });
  }

  /** The data row shown at a displayed row position, under the active sort and filters. */
  dataRowAt(sheet: SheetId, viewRow: number): number {
    return this.engine.dataRowAt(sheet, viewRow);
  }

  /** The displayed position of a data row, or `null` when a filter hides it. */
  viewRowOf(sheet: SheetId, dataRow: number): number | null {
    return this.engine.viewRowOf(sheet, dataRow);
  }

  getVisibleWindow(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
  ): VisibleWindowView {
    return this.engine.getVisibleWindow(sheet, rows, cols);
  }

  getDataWindow(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
  ): VisibleWindowView {
    return this.engine.getDataWindow(sheet, rows, cols);
  }

  getClipboardWindow(
    sheet: SheetId,
    viewRows: { start: number; end: number },
    cols: readonly number[],
    options?: { readonly dataRows?: boolean },
  ): ClipboardWindowView {
    return this.engine.getClipboardWindow(sheet, viewRows, cols, options);
  }

  /**
   * Aggregate one column. Datasource-backed sheets must be fully loaded.
   *
   * @example
   * ```ts
   * import type { SheetwriteStore, SheetId } from "@sheetwrite/core";
   *
   * function totals(store: SheetwriteStore, sheet: SheetId) {
   *   return { total: store.aggregate(sheet, 0, "sum"), average: store.aggregate(sheet, 0, "avg") };
   * }
   * ```
   * @see AggregateOp
   */
  aggregate(sheet: SheetId, col: number, op: AggregateOp): number {
    return this.engine.aggregate(sheet, col, op);
  }

  /**
   * Sort the rows shown on a sheet without moving any cell. Rows sort by `keys`
   * (first key primary; stable); an empty list clears the view sort. The keys
   * are saved in the sheet and export to XLSX as `sortState`. To move the
   * cells, as Excel's Sort does, use `sortRange`.
   *
   * @example
   * ```ts
   * import type { SheetwriteStore } from "@sheetwrite/core";
   *
   * function showLargestFirst(store: SheetwriteStore) {
   *   return store.setViewSort("s1", [{ col: 2, ascending: false }]);
   * }
   * ```
   */
  setViewSort(sheet: SheetId, keys: readonly SortKey[]): ApplyTransactionResult {
    if (keys.length > 0) this.engine.requireCompleteQuery(sheet);
    return this.applyTransaction({ patches: [viewSortPatch(sheet, keys)] }, "structure");
  }

  /**
   * Sort the rows of `range` in place, as Excel's Sort does. Cells move with
   * their row in one undoable transaction, and formulas follow Excel's rules
   * for sorted rows. Hidden and filtered-out rows keep their place. With
   * `hasHeader`, the first row of `range` stays. A sort that would move part of
   * a merged cell or spill range is rejected.
   *
   * @example
   * ```ts
   * import type { SheetwriteStore } from "@sheetwrite/core";
   *
   * function sortByRevenue(store: SheetwriteStore) {
   *   return store.sortRange(
   *     { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 99, col: 3 } },
   *     [{ col: 2, ascending: false }],
   *     { hasHeader: true },
   *   );
   * }
   * ```
   */
  sortRange(
    range: Range,
    keys: readonly SortKey[],
    options: { hasHeader?: boolean } = {},
  ): ApplyTransactionResult {
    this.engine.requireCompleteQuery(range.sheet);
    const plan = this.engine.sortRangePlan(range, keys, options.hasHeader ?? false);
    if (plan.kind === "unchanged") return { status: "noop", epoch: this.epoch, reason: "empty" };
    if (plan.kind === "refused") {
      return {
        status: "rejected",
        epoch: this.epoch,
        issues: [
          {
            kind: "invalid-operation",
            severity: "error",
            operationIndex: 0,
            message: plan.message,
          },
        ],
      };
    }

    return this.applyTransaction({ patches: plan.operations }, "sort");
  }

  /** Sets the filter on one column, or removes it when `filter` is `null`, as one change. */
  setColumnFilter(
    sheet: SheetId,
    col: number,
    filter: ColumnFilter | null,
  ): ApplyTransactionResult {
    if (filter !== null) this.engine.requireCompleteQuery(sheet);
    const patch = columnFilterPatch(this.engine.sheets.sheetMeta(sheet), col, filter);
    if (!patch) return { status: "noop", epoch: this.epoch, reason: "empty" };

    return this.applyTransaction({ patches: [patch] }, "structure");
  }

  /** Filters the column to rows whose text contains `needle`. */
  filterBy(sheet: SheetId, col: number, needle: string): ApplyTransactionResult {
    return this.setColumnFilter(sheet, col, { kind: "contains", text: needle });
  }

  /** The sheet's active column filters, by zero-based column. */
  columnFilters(sheet: SheetId): ReadonlyMap<number, ColumnFilter> {
    return this.engine.columnFilters(sheet);
  }

  /**
   * The resolved value of every cell in `range`, row by row. It reads 4,096
   * rows at a time as you iterate, so `.filter()`, `.map()` and `.take()`
   * stop reading once they have enough; an edit made while you iterate shows
   * in the rows read after it. A full read into arrays is faster with
   * `getDataWindow`. Like any iterator, the result can be read once.
   */
  *cellValues(
    range: Range,
  ): IteratorObject<
    { readonly row: number; readonly col: number; readonly value: CellScalar },
    undefined
  > {
    const { sheet, start: from, end: to } = range;
    const left = Math.min(from.col, to.col);
    const cols = Array.from({ length: Math.abs(to.col - from.col) + 1 }, (_, i) => left + i);
    const bottom = Math.max(from.row, to.row);
    for (let start = Math.min(from.row, to.row); start <= bottom; start += CELL_VALUES_ROWS) {
      const end = Math.min(bottom + 1, start + CELL_VALUES_ROWS);
      const { values } = this.getDataWindow(sheet, { start, end }, cols);
      let index = 0;
      for (let row = start; row < end; row++) {
        // An index loop: `for…of` would make an array iterator per row.
        for (let c = 0; c < cols.length; c++) yield { row, col: cols[c]!, value: values[index++]! };
      }
    }
    return undefined;
  }

  /** The column's distinct shown values in first-seen order, at most `limit` (0 for no limit); blanks count once as `null`. */
  distinctValues(sheet: SheetId, col: number, limit = DEFAULT_DISTINCT_VALUES_LIMIT): CellScalar[] {
    return this.engine.distinctValues(sheet, col, limit);
  }

  /** Hides the given zero-based rows as one undoable change. */
  hideRows(sheet: SheetId, rows: readonly number[]): ApplyTransactionResult {
    const patches = rowVisibilityPatches(this.engine.sheets.sheetMeta(sheet), rows, true);
    return this.applyTransaction({ patches }, "structure");
  }

  /** Shows the given hidden rows again, or every hidden row when `rows` is omitted, as one change. */
  showRows(sheet: SheetId, rows?: readonly number[]): ApplyTransactionResult {
    const meta = this.engine.sheets.sheetMeta(sheet);
    const patches = rowVisibilityPatches(meta, rows ?? [...(meta.hiddenRows ?? [])], false);
    return this.applyTransaction({ patches }, "structure");
  }

  /** The sheet's hidden rows, zero-based. */
  hiddenRows(sheet: SheetId): number[] {
    return this.engine.hiddenRows(sheet);
  }

  /** Adds a collapsible group over rows `start` to `end`, both included, as one change. */
  groupRows(sheet: SheetId, start: number, end: number): ApplyTransactionResult {
    const groups = addRowGroup(this.engine.sheets.sheetMeta(sheet).rowGroups, start, end);
    return this.applyTransaction(
      { patches: [{ op: "setSheetMeta", sheet, patch: { rowGroups: groups } }] },
      "structure",
    );
  }

  /** Removes the row group over rows `start` to `end`. */
  ungroupRows(sheet: SheetId, start: number, end: number): ApplyTransactionResult {
    const groups = removeRowGroup(this.engine.sheets.sheetMeta(sheet).rowGroups, start, end);
    return this.applyTransaction(
      { patches: [{ op: "setSheetMeta", sheet, patch: { rowGroups: groups } }] },
      "structure",
    );
  }

  /** Collapses or expands the row group that starts at `start`. */
  setGroupCollapsed(sheet: SheetId, start: number, collapsed: boolean): ApplyTransactionResult {
    const groups = collapseRowGroup(
      this.engine.sheets.sheetMeta(sheet).rowGroups,
      start,
      collapsed,
    );
    return this.applyTransaction(
      { patches: [{ op: "setSheetMeta", sheet, patch: { rowGroups: groups } }] },
      "structure",
    );
  }

  /** The sheet's collapsible row groups. */
  rowGroups(sheet: SheetId): readonly RowGroup[] {
    return this.engine.rowGroups(sheet);
  }

  /** Where Ctrl+Arrow lands from a cell: the edge of the data block in the direction `dRow`, `dCol`. */
  dataEdge(sheet: SheetId, row: number, col: number, dRow: number, dCol: number): number {
    return this.engine.dataEdge(sheet, row, col, dRow, dCol);
  }

  /**
   * Cells that Find's `query` matches, in row order. `query` takes Excel's
   * wildcards (`*`, `?`, `~`); formula cells match by their formula text
   * unless `lookIn` is `"values"`.
   */
  searchCells(
    sheet: SheetId,
    query: string,
    opts: {
      matchCase?: boolean;
      wholeCell?: boolean;
      columns?: number[];
      lookIn?: "formulas" | "values";
    } = {},
  ): CellAddress[] {
    return cellAddresses(sheet, this.searchCellsFlat(sheet, query, opts));
  }

  /** Like `searchCells`, as one flat `[row, col, row, col, ...]` array. */
  searchCellsFlat(
    sheet: SheetId,
    query: string,
    opts: {
      matchCase?: boolean;
      wholeCell?: boolean;
      columns?: number[];
      lookIn?: "formulas" | "values";
    } = {},
  ): Uint32Array {
    return searchStore(this, this.engine, sheet, query, opts);
  }

  /** Removes the sheet's view sort and filters as one change; a no-op when there are none. */
  clearView(sheet: SheetId): ApplyTransactionResult {
    const patch = clearViewPatch(this.engine.sheets.sheetMeta(sheet));
    if (!patch) return { status: "noop", epoch: this.epoch, reason: "empty" };

    return this.applyTransaction({ patches: [patch] }, "structure");
  }

  viewRowCount(sheet: SheetId): number {
    return this.engine.viewRowCount(sheet);
  }

  /** `true` when the sheet has a view sort or filter. */
  hasView(sheet: SheetId): boolean {
    return this.engine.hasView(sheet);
  }

  ensureColumns(sheet: SheetId, columns: readonly Column[]): void {
    this.load_count += 1;
    const width = this.engine.sheets.sheetMeta(sheet).columns.length;
    this.engine.ensureColumns(sheet, columns);
    if (!this.kept || columns.length <= width) return;

    const copy_of = (list: readonly Column[]) => list.map((column) => ({ ...column }));
    const added = copy_of(columns);
    this.kept.addStep((engine) => engine.ensureColumns(sheet, copy_of(added)), columns.length);
  }

  applyTransaction(
    tx: Transaction,
    reasonOrOptions?: CommitReason | TransactionApplicationOptions,
  ): ApplyTransactionResult;
  applyTransaction(
    tx: Transaction,
    reasonOrOptions: CommitReason | InverseApplicationOptions = {},
  ): ApplyTransactionResult {
    this.assert_engine_running();
    // Each setBlock's `values` and `styleIds` are read once into private
    // copies. An engine-built transaction already went through its layer's
    // ingress, and that layer matches results to its operations by identity.
    const copied =
      Array.isArray(tx.patches) && !isEngineBuiltTransaction(tx)
        ? readBlockArraysOnce(tx.patches)
        : undefined;
    const owned = copied ? { ...tx, patches: copied } : tx;
    const preparation = new TransactionPreparation(owned.patches);
    const options = typeof reasonOrOptions === "string" ? {} : reasonOrOptions;
    const is_from_others = options.source === "remote" && options.localReplay !== true;
    this.unfinished = is_from_others ? null : owned;
    try {
      const result = this.apply_prepared_transaction(owned, reasonOrOptions, preparation);
      this.unfinished = null;
      return result;
    } catch (error) {
      // Change listeners run inside this call too: a trap in a listener's
      // engine read stops the engine the same way.
      const thrown = this.stop_on_trap(error);
      if (this.isRunning) this.unfinished = null;
      throw thrown;
    } finally {
      preparation.dispose();
    }
  }

  /** Admission, policy, application and notification for one transaction, in that order. */
  private apply_prepared_transaction(
    tx: Transaction,
    reason_or_options: CommitReason | InverseApplicationOptions,
    preparation: TransactionPreparation,
  ): ApplyTransactionResult {
    // A transaction built and measured by an engine layer carries its resource
    // record; without one, direct callers pay the full payload walk. An
    // engine-built atomic batch is bounded by the batch ceilings instead.
    const limits = isAtomicBatch(tx.patches)
      ? atomicBatchLimits(this.transaction_resource_limits)
      : this.transaction_resource_limits;
    const admitted_resources = takeAdmittedTransactionResources(tx);
    const resource_resolution = resolveTransactionResourceValidation(
      tx.patches,
      limits,
      admitted_resources,
    );
    const rejected = this.admission_rejection(tx, resource_resolution.result);
    if (rejected) return rejected;

    const options =
      typeof reason_or_options === "string"
        ? { commitReason: reason_or_options }
        : reason_or_options;
    const requested_inverses = options.inverses;
    const commit_reason = options.commitReason ?? "api";
    const source = options.source ?? "local";
    if (tx.epoch !== undefined && tx.epoch !== this.epoch) {
      return { status: "conflict", expectedEpoch: tx.epoch, actualEpoch: this.epoch };
    }

    const policy =
      source === "local"
        ? this.apply_local_policy(tx, commit_reason, limits, preparation)
        : { tx, warnings: [], rejections: [] };
    if ("status" in policy) return policy;

    const effective_tx = policy.tx;
    // Undo and redo only write cells that their edit wrote, so they need no room.
    const is_history_step = commit_reason === "undo" || commit_reason === "redo";
    if (!is_history_step && (source === "local" || options.localReplay === true)) {
      const dirty_capacity_issue = this.engine.unsaved.issue(effective_tx.patches);
      if (dirty_capacity_issue) {
        return { status: "rejected", epoch: this.epoch, issues: [dirty_capacity_issue] };
      }
    }

    if (source === "local") {
      const unloaded = this.engine.loads.refusal(effective_tx.patches);
      if (unloaded) return { status: "rejected", epoch: this.epoch, issues: [unloaded] };
    }

    const cells_max = source === "local" && !is_history_step ? this.filled_cells_max : Infinity;
    const too_many_cells = this.engine.filled.issueBefore(effective_tx.patches, cells_max);
    if (too_many_cells) return { status: "rejected", epoch: this.epoch, issues: [too_many_cells] };

    const remote_load = source === "remote" && options.localReplay !== true;
    const filled_before = this.engine.filled.countNearLimit(effective_tx.patches, cells_max);
    // All or nothing: when the engine refuses an operation, the ones before it are rolled back.
    // An edit that fills too many cells is rolled back as a whole.
    const prefix =
      filled_before === undefined
        ? rollbackPrefix(effective_tx.patches)
        : effective_tx.patches.length;
    const inverses =
      requested_inverses ??
      (prefix > 0 ? this.rollback_controller().inverses("rollback") : undefined);
    if (inverses) this.engine.unsaved.keep(effective_tx.patches);
    let effects: ReturnType<StoreDataEngine["applyPatches"]>;
    try {
      effects = this.engine.applyPatches(effective_tx.patches, {
        remoteLoad: remote_load,
        ownEdit: source === "local",
        keepsSpillHolders:
          source === "local" && commit_reason !== "undo" && commit_reason !== "redo",
        captureChanges: this.listeners.size > 0,
        captureDetailedChanges: this.detailed_change_capture,
        trustedHistory:
          admitted_resources !== undefined &&
          resource_resolution.admitted === admitted_resources &&
          !this.protection_resolver,
        origin: remote_load ? "someone-else" : commit_reason === "undo" ? "undo" : "own",
        isHistoryStep: is_history_step,
        replayPivotSources: source === "remote" || is_history_step,
        beforeApply:
          inverses &&
          ((operations, index) =>
            requested_inverses || index < prefix ? inverses.before(operations, index) : null),
        afterApply: inverses && ((operation, restores) => inverses.after(operation, restores)),
        unread: options.unread,
      });
    } catch (error) {
      inverses?.dispose();
      if (!isEngineTrap(error)) this.engine.unsaved.forget();
      throw error;
    }
    // Listeners and the result hand the operations to callers.
    releaseOwnedArrays();

    if (effects.refused) {
      this.roll_back(effects.appliedPatches, remote_load, inverses);
      const { refused } = effects;
      const index = tx.patches.indexOf(effective_tx.patches[refused.operationIndex]!);
      return {
        status: "rejected",
        epoch: this.epoch,
        issues: [index < 0 ? refused : { ...refused, operationIndex: index }],
      };
    }

    const too_many = this.engine.filled.issueAfter(filled_before, cells_max);
    if (too_many) {
      this.roll_back(effects.appliedPatches, remote_load, inverses);
      return { status: "rejected", epoch: this.epoch, issues: [too_many] };
    }

    this.engine.filled.applied(effects.appliedPatches);
    this.engine.unsaved.forget();
    if (!requested_inverses) inverses?.dispose();

    if (effects.appliedPatches.length === 0) {
      return {
        status: "noop",
        epoch: this.epoch,
        reason: effective_tx.patches.length === 0 ? "empty" : "out-of-bounds",
      };
    }

    const xlsx_source = this.workbook.xlsxSource;
    const kept =
      xlsx_source &&
      withoutStaleXlsxGraphs(xlsx_source, this.workbook.sheets, effects.appliedPatches);
    if (kept) this.workbook.xlsxSource = freezeXlsxSource(kept);

    this.epoch += 1;
    const transaction = appliedTransaction(effective_tx, effects.appliedPatches);
    setTransactionStorageRevision(transaction, effects.storageRevision);
    // The change is made; what stops the engine from here on isn't its fault.
    this.unfinished = null;
    this.kept?.add(transaction, this.load_count, remote_load);
    // A formula of this commit may call a family that is not loaded yet.
    this.go_on_after_stop(() => requestMissingCode(this.workbook.sheets));

    if (this.listeners.size > 0) {
      const event: ChangeEvent = {
        transaction,
        changes: effects.changes ?? [],
        commitReason: commit_reason,
        source,
        epoch: this.epoch,
      };

      this.go_on_after_stop(() => this.engine.captureChartRecalculation(event.epoch));
      for (const listener of this.listeners) this.go_on_after_stop(() => listener(event));
    }

    return {
      status: "applied",
      epoch: this.epoch,
      transaction,
      ...(policy.warnings.length > 0 ? { warnings: policy.warnings } : {}),
      ...(policy.rejections.length > 0 ? { rejections: policy.rejections } : {}),
    };
  }

  /**
   * Runs a step after a change was made. When the engine stops in it, or has
   * stopped before, the change stays made: a restart brings it back, so whoever
   * saves changes must still get it.
   */
  private go_on_after_stop(step: () => void): void {
    try {
      step();
    } catch (error) {
      const thrown = this.stop_on_trap(error);
      if (this.isRunning) throw thrown;
    }
  }

  /** When it fails, the workbook holds half a transaction that nobody was told of, so it stops. */
  private roll_back(
    applied: readonly DocumentOp[],
    remote_load: boolean,
    inverses: TransactionInverses | undefined,
  ): void {
    try {
      takeBackApplied(this.rollback_controller(), this.engine, inverses, applied, remote_load);
    } catch (error) {
      if (isEngineTrap(error)) throw error;
      this.failure = stopStore(this, error);
      throw this.failure;
    }
  }

  /** Captures and restores a transaction's state, as undo does, without history of its own. */
  private rollback_controller(): DocumentController {
    this.rollback_document ??= new DocumentController({
      store: this,
      readOnly: () => false,
      epoch: () => this.epoch,
      materializeVirtualColumns: (patches) => patches,
      onMutationRejected: () => {},
      onHistoryApplied: () => {},
    });
    return this.rollback_document;
  }

  /** Reject a transaction whose payload exceeds its limits or whose operations cannot apply. */
  private admission_rejection(
    tx: Transaction,
    resources: TransactionResourceValidationResult,
  ): ApplyTransactionResult | undefined {
    if (!resources.ok) return { status: "rejected", epoch: this.epoch, issues: [resources.issue] };

    const issue = this.transaction_operation_issue(tx);
    return issue ? { status: "rejected", epoch: this.epoch, issues: [issue] } : undefined;
  }

  /**
   * Run the mutation policy on a local transaction. Permission callbacks
   * receive live operations and may edit them, so the kept operations are
   * admitted again afterwards.
   */
  private apply_local_policy(
    tx: Transaction,
    commit_reason: CommitReason,
    limits: Readonly<TransactionResourceLimits>,
    preparation: TransactionPreparation,
  ): LocalPolicyOutcome | ApplyTransactionResult {
    // Permission callbacks receive the operations; the re-check below must not trust them.
    releaseOwnedArrays();
    const policy = this.policy.evaluate(
      tx.patches,
      commit_reason,
      this.protection_resolver,
      this.mutation_policy,
    );
    if (policy.rejections.length > 0 && policy.patches.length === 0) {
      return { status: "rejected", epoch: this.epoch, issues: policy.rejections };
    }

    const effective_tx =
      policy.patches.length === tx.patches.length ? tx : { ...tx, patches: policy.patches };
    if (this.protection_resolver) {
      preparation.bind(effective_tx.patches);

      // Do not reuse measurements taken before the callbacks ran.
      const callback_resources = resolveTransactionResourceValidation(
        effective_tx.patches,
        limits,
      ).result;
      const rejected = this.admission_rejection(effective_tx, callback_resources);
      if (rejected) return rejected;
    }

    return { tx: effective_tx, warnings: policy.warnings, rejections: policy.rejections };
  }

  /** Calls `fn` after each committed transaction; returns a function that removes it. */
  on(_evt: "change", fn: ChangeListener): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  setDetailedChangeCapture(enabled: boolean): void {
    this.detailed_change_capture = enabled;
  }

  acknowledgeOperations(operations: readonly DocumentOp[], storageRevision?: bigint): void {
    this.confirmation_count += 1;
    // An edit that is saved gives way to newer values of the data source, in a new engine too.
    this.kept?.addStep(
      (engine) => engine.acknowledgeOperations(operations, storageRevision),
      weightOf(operations),
    );
    // The server goes on saving without the engine; a new one learns it from the kept list.
    if (this.isRunning) this.engine.acknowledgeOperations(operations, storageRevision);
  }

  exportSnapshot(): WorkbookSnapshot {
    if (this.is_waiting) throw engineFailedError();
    return this.engine.exportSnapshot(this.document_id, this.document_version);
  }

  /** Updates formulas that name the sheet to its new name. */
  renameSheetFormulaIdentity(sheet: SheetId, name: string): boolean {
    this.load_count += 1;
    const is_renamed = this.engine.renameSheetFormulaIdentity(sheet, name);
    this.kept?.addStep((engine) => engine.renameSheetFormulaIdentity(sheet, name));
    return is_renamed;
  }

  /** Turns references to a deleted sheet into `#REF!` in the remaining formulas. */
  removeSheetFormulaIdentity(sheet: SheetId): boolean {
    this.load_count += 1;
    const is_removed = this.engine.removeSheetFormulaIdentity(sheet);
    this.kept?.addStep((engine) => engine.removeSheetFormulaIdentity(sheet));
    return is_removed;
  }

  /** Writes a data source's page. Cells for which `protect` returns `true` keep their value; `columnTypes` are the source's. */
  loadPage(
    sheet: SheetId,
    page: DataSourcePage,
    protect?: (addr: CellAddress) => boolean,
    columnTypes?: DataColumnTypes,
  ): void {
    this.assert_engine_running();
    this.load_count += 1;
    // A grid asks its data source again after a restart. For the pages of an app nobody asks.
    const kept = this.engine.loads.awaitsPages ? null : this.kept;
    const spared = new Set<string>();
    const place = ({ row, col }: CellAddress) => `${row},${col}`;
    const spares =
      protect &&
      ((addr: CellAddress) => {
        const is_spared = protect(addr);
        if (is_spared && kept) spared.add(place(addr));
        return is_spared;
      });
    try {
      this.engine.loadPage(sheet, page, spares, columnTypes);
    } catch (error) {
      throw this.stop_on_trap(error);
    }
    if (!kept) return;

    const own_page = copyOfPage(page);
    const is_spared = protect && ((addr: CellAddress) => spared.has(place(addr)));
    kept.addStep(
      (engine) => engine.loadPage(sheet, own_page, is_spared, columnTypes),
      page.rows.length * page.columns.reduce((sum, { keys }) => sum + keys.length, 0),
    );
  }

  /** Calls `dispose()`, so `using store = new SheetwriteStore(…)` frees the engine memory when its scope ends, also on a throw. */
  [Symbol.dispose](): void;
  [DISPOSE](): void {
    this.dispose();
  }

  /** Frees the engine memory this store holds; do not use the store afterwards. */
  dispose(): void {
    forgetEngineFamilies(this.family_watcher);
    // A stopped instance can throw from any call, even `free`. Its linear
    // memory goes with the instance when the last of its stores is collected.
    if (this.generation !== engineGeneration()) return;

    this.engine.dispose();
  }

  private get isRunning(): boolean {
    return !this.failure && this.generation === engineGeneration();
  }

  /** Refuse work once the engine stopped: its instance can be half-written. */
  private assert_engine_running(): void {
    if (this.failure) throw this.failure;
    if (this.generation !== engineGeneration()) throw engineFailedError();
  }

  private stop_on_trap(error: unknown): unknown {
    return isEngineTrap(error) ? stopEngine(error, this.generation) : error;
  }

  /**
   * The first operation that is malformed, breaks sheet lifecycle, names a
   * missing sheet, or grows a sheet past a document limit.
   */
  private transaction_operation_issue(tx: Transaction): MutationIssue | undefined {
    // Copied only once an operation adds, removes, renames, moves or hides a
    // sheet; until then the registry answers which sheets exist.
    let sheet_lifecycle: SheetLifecycleState | undefined;
    let growth: SheetGrowth | undefined;
    for (let operation_index = 0; operation_index < tx.patches.length; operation_index++) {
      const operation_path = `transaction.patches[${operation_index}]`;
      const operation = tx.patches[operation_index];
      const unsafe_error = validateDocumentOperationShape(operation, operation_path).find(
        (error) => error.code !== "out-of-bounds",
      );
      if (unsafe_error || !operation) {
        return {
          kind: "invalid-operation",
          severity: "error",
          operationIndex: operation_index,
          message: unsafe_error?.message ?? "Operation is missing",
        };
      }

      const lifecycle = isSheetLifecycleOperation(operation)
        ? applySheetLifecycleOperation(
            (sheet_lifecycle ??= createSheetLifecycleState(this.engine.getWorkbook().sheets)),
            operation,
          )
        : null;
      if (lifecycle && !lifecycle.ok) {
        return {
          kind: "sheet-lifecycle",
          severity: "error",
          code: lifecycle.code,
          sheet:
            operation.op === "addSheet"
              ? operation.sheet.id
              : (patchSheetId(operation) ?? undefined),
          operationIndex: operation_index,
          message: SHEET_LIFECYCLE_MESSAGES[lifecycle.code],
        };
      }

      const required_sheets = required_operation_sheets(operation, lifecycle === null);
      const missing_sheet = required_sheets.find((sheet) =>
        sheet_lifecycle
          ? !sheet_lifecycle.sheets.some((candidate) => candidate.id === sheet)
          : this.engine.sheets.find(sheet) === undefined,
      );
      if (missing_sheet !== undefined) {
        return {
          kind: "invalid-operation",
          severity: "error",
          operationIndex: operation_index,
          message: `Sheet ${missing_sheet} does not exist`,
        };
      }

      if (operation.op === "addRows" || operation.op === "addColumns") {
        growth ??= this.sheet_growth();
        const issue = growth.grow(
          operation.sheet,
          operation.op === "addRows" ? operation.count : 0,
          operation.op === "addColumns" ? operation.columns.length : 0,
        );
        if (issue) return issue;
      }
    }

    return undefined;
  }

  /** Every sheet's dimensions now, for {@link SheetGrowth}. */
  private sheet_growth(): SheetGrowth {
    const sheets = new Map<SheetId, SheetDimensions>();
    for (const sheet of this.engine.getWorkbook().sheets) {
      sheets.set(sheet.id, {
        name: sheet.name,
        rows: sheet.rowCount,
        columns: sheet.columns.length,
      });
    }
    return new SheetGrowth(sheets, this.snapshot_resource_limits);
  }
}

/** Every sheet a new sheet's snapshot refers to, which must exist once it is added. */
function added_sheet_references(sheet: SheetSnapshot): SheetId[] {
  const required_sheets: SheetId[] = [];
  for (const rule of sheet.conditionalFormats ?? []) {
    required_sheets.push(rule.range.sheet);
  }

  for (const hyperlink of sheet.hyperlinks ?? []) {
    for (const range of hyperlink.ranges) required_sheets.push(range.sheet);
    if (hyperlink.target.kind === "internal") {
      required_sheets.push(hyperlink.target.range.sheet);
    }
  }

  for (const rule of sheet.validationRules ?? []) {
    required_sheets.push(rule.range.sheet);
  }

  for (const entry of sheet.protectedRanges ?? []) {
    for (const range of entry.ranges) required_sheets.push(range.sheet);
  }

  for (const note of sheet.notes ?? []) required_sheets.push(note.addr.sheet);
  for (const chart of sheet.charts ?? []) {
    for (const range of chartSourceRanges(chart)) required_sheets.push(range.sheet);
  }

  return required_sheets;
}

/**
 * Sheets an operation reads or writes. The primary sheet is included unless
 * sheet lifecycle already checked it.
 */
function required_operation_sheets(operation: DocumentOp, include_primary: boolean): SheetId[] {
  if (operation.op === "addSheet") return added_sheet_references(operation.sheet);

  const required_sheets: SheetId[] = [];
  const primary_sheet = patchSheetId(operation);
  if (include_primary && primary_sheet !== null) required_sheets.push(primary_sheet);

  if (operation.op === "moveCells") {
    required_sheets.push(operation.to.sheet);
  } else if (operation.op === "setNamedRange") {
    if (operation.namedRange.range) required_sheets.push(operation.namedRange.range.sheet);
    if (operation.namedRange.scope !== undefined) {
      required_sheets.push(operation.namedRange.scope);
    }
  } else if (operation.op === "removeNamedRange" && operation.scope !== undefined) {
    required_sheets.push(operation.scope);
  } else if (operation.op === "setHyperlink") {
    required_sheets.push(...operation.hyperlink.ranges.map((range) => range.sheet));
    if (operation.hyperlink.target.kind === "internal") {
      required_sheets.push(operation.hyperlink.target.range.sheet);
    }
  } else if (operation.op === "setValidationRule") {
    required_sheets.push(operation.rule.range.sheet);
  } else if (operation.op === "setProtectedRange") {
    required_sheets.push(...operation.protectedRange.ranges.map((range) => range.sheet));
  } else if (operation.op === "setSheetMeta") {
    for (const rule of operation.patch.conditionalFormats ?? []) {
      required_sheets.push(rule.range.sheet);
    }
  } else if (operation.op === "setChart") {
    for (const range of chartSourceRanges(operation.chart)) required_sheets.push(range.sheet);
  } else if (
    operation.op === "setPivot" &&
    !operation.pivot.source.invalid &&
    "range" in operation.pivot.source
  ) {
    required_sheets.push(operation.pivot.source.range.sheet);
  }

  return required_sheets;
}
