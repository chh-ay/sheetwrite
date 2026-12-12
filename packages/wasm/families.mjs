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

/**
 * The compiled engine a host handed over (`{ engine, families }`), checked: the primary and every
 * family must be a `WebAssembly.Module`. Undefined for any other source (a URL, a `Request`,
 * bytes, or the primary module alone).
 * @param {unknown} source
 * @returns {{ engine: WebAssembly.Module, families: Readonly<Record<string, WebAssembly.Module>> } | undefined}
 */
export function engineModulesOf(source) {
  if (typeof source !== "object" || source === null || !("families" in source)) return undefined;
  const { engine, families } = /** @type {{ engine?: unknown, families?: unknown }} */ (source);
  const given = typeof families === "object" && families !== null ? families : {};
  const missing = FAMILY_NAMES.filter(
    (name) => !(/** @type {Record<string, unknown>} */ (given)[name] instanceof WebAssembly.Module),
  );
  if (!(engine instanceof WebAssembly.Module)) missing.unshift("engine");
  if (missing.length > 0) {
    throw new TypeError(
      `Sheetwrite: the compiled engine needs a WebAssembly.Module for ${missing.join(", ")}`,
    );
  }
  return /** @type {{ engine: WebAssembly.Module, families: Readonly<Record<string, WebAssembly.Module>> }} */ (
    source
  );
}

/** @param {number} mask */
export function familyNames(mask) {
  return Object.keys(FAMILY_BITS).filter((name) => (mask & (1 << FAMILY_BITS[name])) !== 0);
}

/** `names` and every family they require; loading one loads the other with it. @param {readonly string[]} names */
function with_requirements(names) {
  return [...new Set(names.flatMap((name) => [name, ...(FAMILY_REQUIRES[name] ?? [])]))];
}

/**
 * Each family's shadow stack. Family frames are at most a few KiB (the largest measured is 4,192
 * bytes); LAMBDA recurses through its own family up to the formula recursion limit, so it gets
 * more.
 */
const STACK_BYTES = 64 * 1024;
const DEEP_STACK_BYTES = 256 * 1024;
const STACK_ALIGN = 16;

/**
 * @param {{ compile(name: string): Promise<WebAssembly.Module>, compileSync?(name: string): WebAssembly.Module }} source
 */
export function createFamilyLoader(source) {
  /** @type {Map<string, WebAssembly.Module>} */
  const compiled = new Map();
  /** Modules the host compiled and handed over; they replace reading or fetching each file. */
  /** @type {Readonly<Record<string, WebAssembly.Module>> | undefined} */
  let given;
  /** @type {Map<string, Promise<WebAssembly.Module>>} */
  const in_flight = new Map();
  /** @type {Set<WeakRef<WebAssembly.Instance>>} */
  const instances = new Set();
  /** @type {Set<(mask: number) => void>} */
  const listeners = new Set();
  /** Families a failed load was asked for; the next check asks for them again. */
  let retry_mask = 0;

  function resident_mask() {
    let mask = 0;
    for (const name of compiled.keys()) mask |= 1 << FAMILY_BITS[name];
    return mask;
  }

  /**
   * Instantiates a family into one engine instance, with its own shadow stack in that
   * instance's memory. The stack check the family module carries traps on overflow.
   * @param {WebAssembly.Instance} instance @param {string} name @param {WebAssembly.Module} module
   */
  function install(instance, name, module) {
    const size = name === "lambda" ? DEEP_STACK_BYTES : STACK_BYTES;
    const bottom = instance.exports.__wbindgen_malloc(size, STACK_ALIGN) >>> 0;
    const top = bottom + size;
    const family = new WebAssembly.Instance(module, {
      primary: instance.exports,
      env: { stack_top: top },
    });
    family.exports.__set_stack_limits(top, bottom);
  }

  /** @param {Iterable<string>} names */
  function install_everywhere(names) {
    const mask = resident_mask();
    for (const reference of instances) {
      const instance = reference.deref();
      if (instance === undefined) {
        instances.delete(reference);
        continue;
      }
      for (const name of names)
        install(instance, name, /** @type {WebAssembly.Module} */ (compiled.get(name)));
      instance.exports.setResidentFamilies(mask);
    }
  }

  /** The factory's hook: an engine instance whose exports are ready. @param {WebAssembly.Instance} instance */
  function attach(instance) {
    for (const [name, module] of compiled) install(instance, name, module);
    instance.exports.setResidentFamilies(resident_mask());
    instances.add(new WeakRef(instance));
  }

  /**
   * Loads `names` into every live instance; resolves with the bits that became resident.
   * The families of a failed load stay requested, so the next `loadPending` tries them again.
   * @param {readonly string[]} names
   */
  async function load(names) {
    const wanted = with_requirements(names).filter((name) => !compiled.has(name));
    let modules;
    try {
      modules = await Promise.all(
        wanted.map((name) => {
          let compiling = in_flight.get(name);
          if (compiling === undefined) {
            // A failed fetch or compile is forgotten, so the next request tries again.
            const handed_over = given?.[name];
            compiling = (
              handed_over === undefined ? source.compile(name) : Promise.resolve(handed_over)
            ).catch((error) => {
              in_flight.delete(name);
              throw error;
            });
            in_flight.set(name, compiling);
          }
          return compiling;
        }),
      );
    } catch (error) {
      for (const name of wanted) if (!compiled.has(name)) retry_mask |= 1 << FAMILY_BITS[name];
      throw error;
    }

    const arrived = [];
    for (const [index, name] of wanted.entries()) {
      in_flight.delete(name);
      if (compiled.has(name)) continue;
      compiled.set(name, /** @type {WebAssembly.Module} */ (modules[index]));
      arrived.push(name);
    }
    if (arrived.length === 0) return 0;

    install_everywhere(arrived);
    const mask = arrived.reduce((bits, name) => bits | (1 << FAMILY_BITS[name]), 0);
    for (const listener of listeners) listener(mask);
    return mask;
  }

  /** Compiles and installs `names` before returning: Node, tests and headless hosts. @param {readonly string[]} names */
  function preload_sync(names) {
    const compile_sync = source.compileSync;
    if (given === undefined && compile_sync === undefined)
      throw new Error("Sheetwrite: this loader cannot compile synchronously");
    const arrived = with_requirements(names).filter((name) => !compiled.has(name));
    for (const name of arrived) {
      compiled.set(
        name,
        given?.[name] ?? /** @type {NonNullable<typeof compile_sync>} */ (compile_sync)(name),
      );
    }
    install_everywhere(arrived);
    const mask = arrived.reduce((bits, name) => bits | (1 << FAMILY_BITS[name]), 0);
    if (mask !== 0) for (const listener of listeners) listener(mask);
  }

  /** The families any live instance asked for while they were not resident. */
  function take_pending() {
    let mask = 0;
    for (const reference of instances) {
      const instance = reference.deref();
      if (instance !== undefined) mask |= instance.exports.takePendingFamilies() >>> 0;
    }
    return mask;
  }

  /** Loads what engine calls asked for since the last check; resolves with the bits that arrived. */
  function load_pending() {
    const mask = take_pending() | retry_mask;
    retry_mask = 0;
    return mask === 0 ? Promise.resolve(0) : load(familyNames(mask));
  }

  /** @param {(mask: number) => void} listener */
  function on_resident(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  /** Whether `name`'s module is installed in every live engine instance. @param {string} name */
  function is_resident(name) {
    return compiled.has(name);
  }

  /**
   * Use the host's compiled family modules instead of reading or fetching each file.
   * @param {Readonly<Record<string, WebAssembly.Module>>} modules
   */
  function provide(modules) {
    given = modules;
  }

  return {
    attach,
    provide,
    load,
    preloadSync: preload_sync,
    loadPending: load_pending,
    onResident: on_resident,
    isResident: is_resident,
  };
}
