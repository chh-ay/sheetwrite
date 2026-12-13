import type { CellAddress } from "../types/coordinates.js";

/** The tagged result the engine shows as `#BUSY!` while a call runs. */
const BUSY_RESULT = "e#BUSY!";

/** The tagged result of a rejected call: `#VALUE!`, as Excel shows it. */
const REJECTED_RESULT = "e";

/**
 * Settled results kept per store. A non-volatile function's result depends
 * only on its arguments, so a later recalculation reuses it instead of
 * calling the host again; the oldest results go first past this count.
 */
const MAX_KEPT_RESULTS = 10_000;

/** A tagged engine result (see `host-call.ts`); `undefined` is an empty result. */
type TaggedResult = string | undefined;

/** What the calls of one store read and change on it. */
export interface AsyncCallHost {
  /** Recalculates the callers of `names` and sends one change event. */
  recalculate(names: readonly string[]): void;
  /** The formula text of `cell`, or `null` when it holds none or its sheet is gone. */
  formulaAt(cell: CellAddress): string | null;
}

/** One call still running, shared by every formula that asked with the same arguments. */
interface RunningCall {
  readonly name: string;
  readonly volatile: boolean;
  readonly controller: AbortController;
  /** Keys of the cells waiting for it (see {@link cell_key}). */
  readonly cells: Set<string>;
}

/** The call a cell waits for. */
interface Waiting {
  readonly key: string;
  readonly name: string;
  readonly cell: CellAddress;
}

function cell_key(cell: CellAddress): string {
  return `${cell.sheet}\u0000${cell.row}\u0000${cell.col}`;
}

/**
 * The async calls of host functions on one store. Calls with the same
 * function and arguments share one promise and one result. A settled result
 * recalculates only the formulas that call the function, and their
 * dependents. A call that no cell waits for any more is aborted.
 */
export class AsyncCalls {
  private readonly running = new Map<string, RunningCall>();
  private readonly results = new Map<string, TaggedResult>();
  /** Keys of `results` that a volatile function returned. */
  private readonly volatile_results = new Set<string>();
  private readonly waiting = new Map<string, Waiting>();
  private readonly settled_names = new Set<string>();
  /** Keys of `results` that Cancel set; they show once, then the next calculation calls again. */
  private readonly cancelled = new Set<string>();
  private readonly pending_listeners = new Set<(pending: number) => void>();
  private pending_scheduled = false;
  private flush_scheduled = false;
  /** Set while this tracker recalculates callers, so volatile results stay. */
  private recalculating = false;
  /** Set for the rest of a task once a recalculation dropped the volatile results. */
  private volatile_round = false;
  private idle_waiters: (() => void)[] = [];
  private disposed = false;

  constructor(private readonly host: AsyncCallHost) {}

  /**
   * The known result of the call `key` for `cell`: the settled result, or
   * `#BUSY!` while it runs; `null` when the host must be called.
   */
  lookup(
    key: string,
    volatile: boolean,
    cell: CellAddress | null,
  ): { readonly result: TaggedResult } | null {
    if (volatile) this.start_volatile_round();
    if (this.results.has(key)) {
      const result = this.results.get(key);
      // Most recently used last, so the oldest results are dropped first.
      this.results.delete(key);
      this.results.set(key, result);
      if (cell !== null) this.leave(cell_key(cell));
      return { result };
    }
    const call = this.running.get(key);
    if (call === undefined) return null;
    this.wait(cell, key, call);
    return { result: BUSY_RESULT };
  }

  /** Tracks `promise`, the call `key` of `name` that `cell` started; returns `#BUSY!`. */
  start(
    key: string,
    call: {
      readonly name: string;
      readonly volatile: boolean;
      readonly controller: AbortController;
    },
    promise: PromiseLike<unknown>,
    cell: CellAddress | null,
    encode: (result: unknown) => TaggedResult,
  ): string {
    const running: RunningCall = { ...call, cells: new Set() };
    this.running.set(key, running);
    this.pending_changed();
    this.wait(cell, key, running);
    promise.then(
      (value) => this.settle(key, running, encode(value)),
      () => this.settle(key, running, REJECTED_RESULT),
    );
    return BUSY_RESULT;
  }

  /**
   * Releases the cells whose formula no longer calls the function they wait
   * for, after the store changed: an edit, a clear, a removed sheet.
   */
  afterChange(): void {
    if (this.waiting.size === 0) return;
    for (const [key, entry] of this.waiting) {
      const formula = this.host.formulaAt(entry.cell);
      if (formula === null || !formula.toUpperCase().includes(entry.name)) this.release(key, entry);
    }
  }

  /**
   * Calls `listener` with the number of running calls after a task in which
   * it changed, and at once while calls run; returns the unsubscribe.
   */
  onPendingChange(listener: (pending: number) => void): () => void {
    this.pending_listeners.add(listener);
    if (this.running.size > 0) listener(this.running.size);
    return () => this.pending_listeners.delete(listener);
  }

  /**
   * Aborts every running call. Its cells show `#VALUE!`, as for a rejected
   * call, until they calculate again, which calls the host again.
   */
  cancel(): void {
    for (const [key, call] of [...this.running]) {
      this.settle(key, call, REJECTED_RESULT);
      this.cancelled.add(key);
      call.controller.abort();
    }
  }

  /** Resolves once no call runs and every settled result is shown. */
  whenIdle(): Promise<void> {
    if (this.is_idle()) return Promise.resolve();
    const { promise, resolve } = Promise.withResolvers<void>();
    this.idle_waiters.push(resolve);
    return promise;
  }

  /** Aborts every running call; nothing settles afterwards. */
  dispose(): void {
    this.disposed = true;
    for (const call of this.running.values()) call.controller.abort();
    this.running.clear();
    this.waiting.clear();
    this.results.clear();
    this.volatile_results.clear();
    this.settled_names.clear();
    this.cancelled.clear();
    this.wake_idle_waiters();
    this.pending_changed();
  }

  /** Reports the running count to the listeners once the current task is done. */
  private pending_changed(): void {
    if (this.pending_scheduled || this.pending_listeners.size === 0) return;
    this.pending_scheduled = true;
    queueMicrotask(() => {
      this.pending_scheduled = false;
      const pending = this.running.size;
      for (const listener of this.pending_listeners) listener(pending);
    });
  }

  private is_idle(): boolean {
    return this.running.size === 0 && !this.flush_scheduled;
  }

  /**
   * A volatile function runs again at each recalculation, as `RAND` does, so
   * the first volatile call of a recalculation drops the volatile results.
   * A recalculation is synchronous: the calls of one share a task.
   */
  private start_volatile_round(): void {
    if (this.recalculating || this.volatile_round) return;
    this.volatile_round = true;
    queueMicrotask(() => {
      this.volatile_round = false;
    });
    for (const key of this.volatile_results) this.results.delete(key);
    this.volatile_results.clear();
  }

  private wait(cell: CellAddress | null, key: string, call: RunningCall): void {
    if (cell === null) return;
    const waiting_key = cell_key(cell);
    const previous = this.waiting.get(waiting_key);
    if (previous?.key === key) return;
    if (previous !== undefined) this.release(waiting_key, previous);
    this.waiting.set(waiting_key, { key, name: call.name, cell });
    call.cells.add(waiting_key);
  }

  private leave(waiting_key: string): void {
    const previous = this.waiting.get(waiting_key);
    if (previous !== undefined) this.release(waiting_key, previous);
  }

  private release(waiting_key: string, entry: Waiting): void {
    this.waiting.delete(waiting_key);
    const call = this.running.get(entry.key);
    if (call === undefined) return;
    call.cells.delete(waiting_key);
    if (call.cells.size > 0) return;
    this.running.delete(entry.key);
    call.controller.abort();
    this.pending_changed();
    if (this.is_idle()) this.wake_idle_waiters();
  }

  private settle(key: string, call: RunningCall, result: TaggedResult): void {
    // An aborted call, or one a later call with the same key replaced, has no reader.
    if (this.disposed || this.running.get(key) !== call) return;
    this.running.delete(key);
    this.pending_changed();
    for (const waiting_key of call.cells) {
      if (this.waiting.get(waiting_key)?.key === key) this.waiting.delete(waiting_key);
    }
    this.keep(key, result, call.volatile);
    this.settled_names.add(call.name);
    if (this.flush_scheduled) return;
    this.flush_scheduled = true;
    // Results that settle in the same task recalculate together.
    queueMicrotask(() => this.flush());
  }

  private keep(key: string, result: TaggedResult, volatile: boolean): void {
    this.results.set(key, result);
    if (volatile) this.volatile_results.add(key);
    if (this.results.size <= MAX_KEPT_RESULTS) return;
    const oldest = this.results.keys().next();
    if (oldest.done === true) return;
    this.results.delete(oldest.value);
    this.volatile_results.delete(oldest.value);
  }

  private flush(): void {
    this.flush_scheduled = false;
    if (this.disposed) return;
    const names = [...this.settled_names];
    this.settled_names.clear();
    this.recalculating = true;
    try {
      this.host.recalculate(names);
    } finally {
      this.recalculating = false;
      for (const key of this.cancelled) {
        this.results.delete(key);
        this.volatile_results.delete(key);
      }
      this.cancelled.clear();
      if (this.is_idle()) this.wake_idle_waiters();
    }
  }

  private wake_idle_waiters(): void {
    const waiters = this.idle_waiters;
    this.idle_waiters = [];
    for (const wake of waiters) wake();
  }
}
