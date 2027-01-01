/**
 * Engine families: the modules `wasm-split` moved out of the primary engine.
 *
 * Each family compiles once per page or process and is instantiated into every live engine
 * instance, sharing that instance's memory and table. An instance created later gets every
 * family compiled so far before its first call. The engine records the families a call needed
 * while they were not resident; `loadPending()` reads that mask and loads them, then the
 * listeners recalculate (`CellStore.recalculateFamilies(mask)`).
 */
import {
  FAMILY_BITS,
  FAMILY_NAMES,
  FAMILY_REQUIRES,
  FAMILY_URLS,
} from "./pkg/sheetwrite_families.js";

export { FAMILY_BITS, FAMILY_NAMES, FAMILY_URLS };

/** @param {number} mask */
export function familyNames(mask) {
  return Object.keys(FAMILY_BITS).filter((name) => (mask & (1 << FAMILY_BITS[name])) !== 0);
}

/** `names` and every family they require; loading one loads the other with it. @param {readonly string[]} names */
function with_requirements(names) {
  const unknown = names.find((name) => !Object.hasOwn(FAMILY_BITS, name));
  if (unknown !== undefined) {
    throw new Error(
      `Sheetwrite: there is no engine family "${unknown}". Remove it from the list that names it, such as an add-on's engineFamilies. The families are ${FAMILY_NAMES.join(", ")}.`,
    );
  }
  return [...new Set(names.flatMap((name) => [name, ...(FAMILY_REQUIRES[name] ?? [])]))];
}

/**
 * Each family's shadow stack. Family frames are at most a few KiB (the largest measured is 4,192
 * bytes). LAMBDA recurses through its own family up to the formula recursion limit, a DAX measure
 * through every measure it names, and a calculated pivot field through its nested functions, so
 * they get more. The rest holds the evaluator, which nests as deep as a formula does; the engine
 * counts on 1 MiB for it.
 */
const STACK_BYTES = 64 * 1024;
const DEEP_STACK_BYTES = 256 * 1024;
/** @type {Readonly<Record<string, number>>} */
const DEEPER_STACKS = {
  rest: 1024 * 1024,
  array: DEEP_STACK_BYTES,
  dax: DEEP_STACK_BYTES,
  lambda: DEEP_STACK_BYTES,
  pivot: DEEP_STACK_BYTES,
};
const STACK_ALIGN = 16;

/**
 * The pauses before a family that failed to load is tried again. After the last one it is
 * tried when the browser is back online, and when a change needs it.
 */
const RETRY_PAUSES_MS = [1_000, 2_000, 4_000, 8_000];

/** @param {readonly string[]} names */
function mask_of(names) {
  return names.reduce((bits, name) => bits | (1 << FAMILY_BITS[name]), 0);
}

/**
 * @param {{ compile(name: string, isRetry: boolean): Promise<WebAssembly.Module>, compileSync?(name: string): WebAssembly.Module }} source
 */
export function createFamilyLoader(source) {
  /** @type {Map<string, WebAssembly.Module>} */
  const compiled = new Map();
  /** Compiled families that wait for one they require. @type {Map<string, WebAssembly.Module>} */
  const fetched = new Map();
  /** @type {Map<string, Promise<void>>} */
  const in_flight = new Map();
  /** @type {Set<WeakRef<WebAssembly.Instance>>} */
  const instances = new Set();
  /** @type {Set<(mask: number) => void>} */
  const listeners = new Set();
  /** @type {Set<(names: string[], error: unknown) => void>} */
  const failure_listeners = new Set();
  /** @type {Set<(is_awaiting: boolean) => void>} */
  const awaiting_listeners = new Set();
  /** @type {Set<() => void>} */
  const asked_listeners = new Set();
  /** Whether an engine asked and nobody has called {@link load_pending} since. */
  let is_asked = false;
  /** Families that cells or a feature wait for; a `load` of its own reports to its caller alone. @type {Set<string>} */
  const awaited = new Set();
  /** The awaited families whose last load failed, with its error. @type {Map<string, unknown>} */
  const failed = new Map();
  /** Why the last try of each family that isn't there failed, whoever asked for it. @type {Map<string, unknown>} */
  const errors = new Map();
  /** How many of {@link RETRY_PAUSES_MS} this outage used. */
  let tries = 0;
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let retry_timer;
  /** The families of this outage that were reported. @type {Set<string>} */
  const reported = new Set();
  /** What {@link awaiting_listeners} were told last. */
  let is_awaiting = false;

  function resident_mask() {
    return mask_of([...compiled.keys()]);
  }

  /**
   * Instantiates a family into one engine instance, with its own shadow stack in that
   * instance's memory. The stack check the family module carries traps on overflow, so the
   * engine is told where the stack is and stops a deep evaluation before it gets there.
   * @param {WebAssembly.Instance} instance @param {string} name @param {WebAssembly.Module} module
   */
  function install(instance, name, module) {
    const size = DEEPER_STACKS[name] ?? STACK_BYTES;
    const bottom = instance.exports.__wbindgen_malloc(size, STACK_ALIGN) >>> 0;
    const top = bottom + size;
    let family;
    try {
      family = new WebAssembly.Instance(module, {
        primary: instance.exports,
        env: { stack_top: top },
      });
    } catch (error) {
      instance.exports.__wbindgen_free(bottom, size, STACK_ALIGN);
      if (!(error instanceof WebAssembly.LinkError)) throw error;

      throw new Error(
        `Sheetwrite: ${FAMILY_URLS[name]()} is from another build than the engine. Serve all files of @sheetwrite/wasm from one version; a cache may still hold an old one.`,
        { cause: error },
      );
    }
    family.exports.__set_stack_limits(top, bottom);
    instance.exports.setFamilyStack(FAMILY_BITS[name], bottom, top);
  }

  function live_instances() {
    const live = [];
    for (const reference of instances) {
      const instance = reference.deref();
      if (instance === undefined) instances.delete(reference);
      else live.push(instance);
    }
    return live;
  }

  /** The factory's hook: an engine instance whose exports are ready. @param {WebAssembly.Instance} instance */
  function attach(instance) {
    for (const [name, module] of compiled) install(instance, name, module);
    instance.exports.setResidentFamilies(resident_mask());
    instances.add(new WeakRef(instance));
  }

  /**
   * Installs the fetched families that have every family they require, wherever
   * the others are: one that is slow or fails holds back none that need it not.
   */
  function install_fetched() {
    const ready = [...fetched.keys()].filter((name) =>
      with_requirements([name]).every((needed) => fetched.has(needed) || compiled.has(needed)),
    );
    const live = live_instances();
    const arrived = [];
    // What a family requires goes first: without it, the family waits on.
    for (const name of new Set(ready.flatMap((each) => with_requirements([each]).reverse()))) {
      const module = fetched.get(name);
      if (
        module === undefined ||
        with_requirements([name]).some((needed) => needed !== name && !compiled.has(needed))
      )
        continue;

      fetched.delete(name);
      try {
        for (const instance of live) install(instance, name, module);
      } catch (error) {
        note_failure(name, error);
        continue;
      }
      compiled.set(name, module);
      // A family that waited for this one may be refused only now, and then gets tries of its own.
      tries = 0;
      awaited.delete(name);
      failed.delete(name);
      errors.delete(name);
      arrived.push(name);
    }
    if (arrived.length === 0) return;

    if (failed.size === 0) end_outage();
    for (const instance of live) instance.exports.setResidentFamilies(resident_mask());
    // No formula waits for the rest, so nobody calculates again for it.
    const awaited_by_formulas = arrived.filter((name) => name !== "rest");
    if (awaited_by_formulas.length > 0) announce(mask_of(awaited_by_formulas));
    // The formulas that recalculated may already wait for another family. That is told a microtask
    // later, too, but whether anybody still waits is told here.
    tell_asked();
    if (awaited.size === 0) tell_awaiting(false);
  }

  /**
   * Fetches, compiles and installs `name` once, however many calls ask for it. What fails is
   * noted in {@link errors}.
   * @param {string} name
   */
  function fetch_family(name) {
    if (fetched.has(name)) return Promise.resolve();

    let arriving = in_flight.get(name);
    if (arriving === undefined) {
      arriving = source.compile(name, errors.has(name)).then(
        (module) => {
          in_flight.delete(name);
          if (compiled.has(name)) return;
          fetched.set(name, module);
          install_fetched();
        },
        (error) => {
          in_flight.delete(name);
          if (!compiled.has(name)) note_failure(name, error);
        },
      );
      in_flight.set(name, arriving);
    }
    return arriving;
  }

  /**
   * Loads `names` into every live instance; resolves with the bits that became resident.
   * Rejects when one failed, after the others arrived.
   * @param {readonly string[]} names
   */
  async function load(names) {
    const wanted = with_requirements(names).filter((name) => !compiled.has(name));
    await Promise.all(wanted.map(fetch_family));
    throw_failure(wanted);
    return mask_of(wanted);
  }

  /** @param {readonly string[]} names */
  function throw_failure(names) {
    const missing = names.find((name) => errors.has(name));
    if (missing !== undefined) throw errors.get(missing);
  }

  /** Keeps `name` for the next try, when cells or a feature wait for it. @param {string} name @param {unknown} error */
  function note_failure(name, error) {
    errors.set(name, error);
    if (!awaited.has(name)) return;

    if (failed.size === 0) globalThis.addEventListener?.("online", try_again_online);
    failed.set(name, error);
    if (retry_timer !== undefined) return;

    if (tries < RETRY_PAUSES_MS.length) {
      retry_timer = setTimeout(try_again, RETRY_PAUSES_MS[tries]);
      retry_timer.unref?.();
      tries += 1;
    } else if (!reported.has(name)) {
      const names = [...failed.keys()];
      for (const each of names) reported.add(each);
      for (const listener of [...failure_listeners]) listener(names, error);
      tell_awaiting(false);
    }
  }

  /** @param {boolean} now */
  function tell_awaiting(now) {
    if (now === is_awaiting) return;

    is_awaiting = now;
    for (const listener of awaiting_listeners) listener(now);
  }

  function try_again() {
    clearTimeout(retry_timer);
    retry_timer = undefined;
    // Each failure is noted where it happens.
    load([...failed.keys()]).catch(() => {});
  }

  function try_again_online() {
    tries = 0;
    try_again();
  }

  function end_outage() {
    clearTimeout(retry_timer);
    retry_timer = undefined;
    tries = 0;
    reported.clear();
    globalThis.removeEventListener?.("online", try_again_online);
  }

  /** Compiles and installs `names` before returning: Node, tests and headless hosts. @param {readonly string[]} names */
  function preload_sync(names) {
    if (source.compileSync === undefined)
      throw new Error("Sheetwrite: this loader cannot compile synchronously");
    const arrived = with_requirements(names).filter((name) => !compiled.has(name));
    for (const name of arrived) fetched.set(name, source.compileSync(name));
    install_fetched();
    throw_failure(arrived);
  }

  /**
   * Tells the listeners of now which families arrived. A `Set` also visits what is
   * added while it is walked: a listener that listens again would never end the walk.
   * @param {number} mask
   */
  function announce(mask) {
    for (const listener of [...listeners]) if (listeners.has(listener)) listener(mask);
  }

  /**
   * The engine's hook: a call needs a family that isn't there. The call still runs, and an engine
   * that lives briefly may be gone after it, so the listeners hear of it once it has ended.
   */
  function note_asked() {
    is_asked = true;
    queueMicrotask(tell_asked);
  }

  function tell_asked() {
    for (const listener of asked_listeners) listener();
  }

  /** The families any live instance asked for while they were not resident. */
  function take_pending() {
    is_asked = false;
    let mask = 0;
    for (const reference of instances) {
      const instance = reference.deref();
      if (instance !== undefined) mask |= instance.exports.takePendingFamilies() >>> 0;
    }
    return mask;
  }

  /**
   * Loads what engine calls asked for since the last check, and `names`; resolves with the bits
   * that became resident. A failed family waits for its next try; once those are used up, only a
   * call with `retry` tries it again: a change by the user does, a painted frame does not.
   * @param {{ names?: readonly string[], retry?: boolean }} [options]
   */
  function load_pending({ names = [], retry = false } = {}) {
    const wanted = with_requirements([...names, ...familyNames(take_pending())]).filter(
      (name) => !compiled.has(name),
    );
    for (const name of wanted) awaited.add(name);
    if (awaited.size > 0 && reported.size === 0) tell_awaiting(true);

    const starting = wanted.filter((name) => !failed.has(name));
    if (retry && retry_timer === undefined) starting.push(...failed.keys());
    return starting.length === 0 ? Promise.resolve(0) : load(starting);
  }

  /** @param {(mask: number) => void} listener */
  function on_resident(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  /** Calls `listener` once per outage, after the last try of its own. @param {(names: string[], error: unknown) => void} listener */
  function on_failure(listener) {
    failure_listeners.add(listener);
    return () => failure_listeners.delete(listener);
  }

  /**
   * Calls `listener` with `true` when cells begin to wait for a family, and with `false` once every
   * such family has arrived or the loader has given up. If they wait already, it is told at once.
   * @param {(is_awaiting: boolean) => void} listener
   */
  function on_awaiting(listener) {
    awaiting_listeners.add(listener);
    if (is_awaiting) listener(true);

    return () => awaiting_listeners.delete(listener);
  }

  /** Calls `listener` after an engine call that needs a family which isn't there. @param {() => void} listener */
  function on_asked(listener) {
    asked_listeners.add(listener);
    if (is_asked) listener();
  }

  /** Whether an outage was reported and lasts. */
  function has_failed() {
    return reported.size > 0;
  }

  /** Whether `name`'s module is installed in every live engine instance. @param {string} name */
  function is_resident(name) {
    return compiled.has(name);
  }

  return {
    attach,
    noteAsked: note_asked,
    onAsked: on_asked,
    load,
    preloadSync: preload_sync,
    loadPending: load_pending,
    onResident: on_resident,
    onFailure: on_failure,
    onAwaiting: on_awaiting,
    hasFailed: has_failed,
    isResident: is_resident,
  };
}
