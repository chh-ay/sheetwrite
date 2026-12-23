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
 * they get more.
 */
const STACK_BYTES = 64 * 1024;
const DEEP_STACK_BYTES = 256 * 1024;
const DEEP_FAMILIES = new Set(["lambda", "dax", "pivot"]);
const STACK_ALIGN = 16;

/**
 * @param {{ compile(name: string): Promise<WebAssembly.Module>, compileSync?(name: string): WebAssembly.Module }} source
 */
export function createFamilyLoader(source) {
  /** @type {Map<string, WebAssembly.Module>} */
  const compiled = new Map();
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
   * instance's memory. The stack check the family module carries traps on overflow, so the
   * engine is told where the stack is and stops a deep evaluation before it gets there.
   * @param {WebAssembly.Instance} instance @param {string} name @param {WebAssembly.Module} module
   */
  function install(instance, name, module) {
    const size = DEEP_FAMILIES.has(name) ? DEEP_STACK_BYTES : STACK_BYTES;
    const bottom = instance.exports.__wbindgen_malloc(size, STACK_ALIGN) >>> 0;
    const top = bottom + size;
    const family = new WebAssembly.Instance(module, {
      primary: instance.exports,
      env: { stack_top: top },
    });
    family.exports.__set_stack_limits(top, bottom);
    instance.exports.setFamilyStack(FAMILY_BITS[name], bottom, top);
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
            compiling = source.compile(name).catch((error) => {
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
    announce(mask);
    return mask;
  }

  /** Compiles and installs `names` before returning: Node, tests and headless hosts. @param {readonly string[]} names */
  function preload_sync(names) {
    if (source.compileSync === undefined)
      throw new Error("Sheetwrite: this loader cannot compile synchronously");
    const arrived = with_requirements(names).filter((name) => !compiled.has(name));
    for (const name of arrived) compiled.set(name, source.compileSync(name));
    install_everywhere(arrived);
    const mask = arrived.reduce((bits, name) => bits | (1 << FAMILY_BITS[name]), 0);
    if (mask !== 0) announce(mask);
  }

  /**
   * Tells the listeners of now which families arrived. A `Set` also visits what is
   * added while it is walked: a listener that listens again would never end the walk.
   * @param {number} mask
   */
  function announce(mask) {
    for (const listener of [...listeners]) if (listeners.has(listener)) listener(mask);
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

  return {
    attach,
    load,
    preloadSync: preload_sync,
    loadPending: load_pending,
    onResident: on_resident,
    isResident: is_resident,
  };
}
