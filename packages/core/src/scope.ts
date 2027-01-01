/**
 * Lifetime scopes (see GLOSSARY.md: scope, disposer, abort). A scope owns an
 * `AbortController` and a list of disposers. Closing it aborts its signal
 * first, so work that checks the signal stops, then runs the disposers in
 * reverse order of registration. Grid, chrome builds and long operations each
 * have one; a child scope closes with its parent.
 */
export class Scope {
  readonly signal: AbortSignal;
  private readonly controller: AbortController;
  /** Insertion order is registration order; a `Set` lets a finished disposer leave in O(1). */
  private readonly disposers = new Set<() => void>();

  constructor() {
    this.controller = new AbortController();
    this.signal = this.controller.signal;
  }

  get closed(): boolean {
    return this.signal.aborted;
  }

  /**
   * Run `dispose` when the scope closes, or at once when it is already closed.
   * Returns a function that removes `dispose` without running it, for a
   * resource that was freed another way first.
   */
  add(dispose: () => void): () => void {
    if (this.closed) {
      dispose();
      return noop;
    }
    this.disposers.add(dispose);
    return () => {
      this.disposers.delete(dispose);
    };
  }

  /**
   * A scope that closes with this one, with this scope's abort reason. A
   * child that closes first leaves this scope's list, so short operations
   * do not grow it.
   */
  child(): Scope {
    const child = new Scope();
    if (this.closed) {
      child.close(this.signal.reason);
      return child;
    }

    const leave_parent = this.add(() => child.close(this.signal.reason));
    child.add(leave_parent);
    return child;
  }

  /** Call `callback` after `delayMs`, unless the scope closes first. */
  setTimeout(callback: () => void, delayMs: number): void {
    const remove_clear = this.add(() => clearTimeout(timer));
    const timer = setTimeout(() => {
      remove_clear();
      callback();
    }, delayMs);
  }

  /**
   * Run `dispose` after `delayMs`, or at once when the scope closes first, so
   * a resource that must outlive the current task (an object URL that a
   * download still reads) is freed exactly once.
   */
  disposeAfter(dispose: () => void, delayMs: number): void {
    if (this.closed) {
      dispose();
      return;
    }

    const remove_dispose = this.add(() => {
      clearTimeout(timer);
      dispose();
    });
    const timer = setTimeout(() => {
      remove_dispose();
      dispose();
    }, delayMs);
  }

  /**
   * Abort the signal with `reason`, then run every disposer in reverse order.
   * Every disposer runs even when one throws; the first error is thrown after
   * the last one. Closing a closed scope does nothing.
   */
  close(reason?: unknown): void {
    if (this.closed) return;

    this.controller.abort(reason);
    const disposers = [...this.disposers];
    this.disposers.clear();
    const failures = new FirstFailure();
    for (let index = disposers.length - 1; index >= 0; index--) {
      const disposer = disposers[index];
      if (disposer) failures.run(disposer);
    }
    failures.rethrow();
  }
}

/**
 * Runs cleanup steps that must all run even when one throws, and keeps the
 * first error for `rethrow` after the last step.
 */
export class FirstFailure {
  private failure: unknown;
  private failed = false;

  get hasFailed(): boolean {
    return this.failed;
  }

  /** Run `step`, keeping its error when it is the first one. */
  run(step: () => void): void {
    try {
      step();
    } catch (error) {
      if (this.failed) return;

      this.failure = error;
      this.failed = true;
    }
  }

  /** Throw the first kept error, if any step failed. */
  rethrow(): void {
    if (this.failed) throw this.failure;
  }
}

/** What goes wrong in `run`, such as in an app's listener, is reported, and the caller goes on. */
export function runApart(run: () => void): void {
  try {
    run();
  } catch (error) {
    reportError(error);
  }
}

/**
 * One operation of a kind at a time: `next()` closes the scope of the
 * running operation before it opens a new one, so a newer operation aborts
 * the older one.
 */
export class ScopeSlot {
  private readonly parent: Scope;
  private scope: Scope | null = null;

  constructor(parent: Scope) {
    this.parent = parent;
  }

  /** Whether an operation opened here is still running. */
  get active(): boolean {
    return this.scope !== null && !this.scope.closed;
  }

  /** Close the running operation, then open a scope for the next one. */
  next(): Scope {
    this.close();
    this.scope = this.parent.child();
    return this.scope;
  }

  /** The running operation's scope, or a new one when none runs. */
  current(): Scope {
    if (this.scope !== null && !this.scope.closed) return this.scope;
    this.scope = this.parent.child();
    return this.scope;
  }

  close(): void {
    const scope = this.scope;
    this.scope = null;
    scope?.close();
  }
}

/**
 * Give the page one turn (a 0 ms timer). Rejects with the scope's abort
 * reason as soon as the scope closes, and clears the timer then.
 */
export function nextTurn(scope: Scope): Promise<void> {
  const turn = Promise.withResolvers<void>();
  if (scope.closed) {
    turn.reject(scope.signal.reason);
    return turn.promise;
  }

  const remove_stop = scope.add(() => {
    clearTimeout(timer);
    turn.reject(scope.signal.reason);
  });
  const timer = setTimeout(() => {
    remove_stop();
    turn.resolve();
  }, 0);
  return turn.promise;
}

/**
 * The result of `work`, or the abort's reason as soon as `signal` aborts, even
 * when `work` goes on or never settles.
 */
export async function unlessAborted<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  const stopped = Promise.withResolvers<never>();
  const abort = (): void => stopped.reject(signal.reason);
  signal.addEventListener("abort", abort, { once: true });
  if (signal.aborted) abort();

  try {
    return await Promise.race([stopped.promise, work]);
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

/**
 * Whether `error` is the reason of an abort: the `AbortError` that
 * `AbortController.abort()` makes when it gets no reason. An abort is not a
 * failure, so callers that alert the user on failures skip it.
 */
export function isAbortError(error: unknown): boolean {
  return (
    typeof error === "object" && error !== null && "name" in error && error.name === "AbortError"
  );
}

function noop(): void {}

/** Delay that stands in for one animation frame where the host has none. */
const FRAME_FALLBACK_MS = 16;

/** Runs `callback` on the next animation frame, or after 16 ms without one; returns its canceller. */
export function scheduleFrame(callback: () => void): () => void {
  if (globalThis.requestAnimationFrame !== undefined) {
    const frame = requestAnimationFrame(callback);
    return () => cancelAnimationFrame(frame);
  }

  const timer = setTimeout(callback, FRAME_FALLBACK_MS);
  return () => clearTimeout(timer);
}
