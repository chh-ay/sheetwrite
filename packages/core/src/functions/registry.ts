import type { CellStore } from "@sheetwrite/wasm";

import { noteHostFunction } from "../engine.js";
import { errorMessage } from "../error-text.js";
import { SheetwriteError, type SheetwriteErrorMessage } from "../errors.js";
import type { HostFunctionHooks } from "../store/data-engine.js";
import type { SheetRegistry } from "../store/sheet-registry.js";
import { type AsyncCallHost, AsyncCalls } from "./async-calls.js";
import { type HostCall, hostCall, type HostImplementation } from "./host-call.js";
import type { FormulaFunctionMetadata } from "./types.js";

/** The spelling that the formula parser reads as a function call. */
const FUNCTION_NAME = /^[A-Za-z_][A-Za-z0-9_.]*$/u;

interface HostFunctionEntry {
  readonly metadata: FormulaFunctionMetadata;
  /** The host's function, wrapped for the engine's flat argument buffers. */
  readonly call: HostCall;
}

export function invalidFunction(message: SheetwriteErrorMessage, name: string): SheetwriteError {
  return new SheetwriteError("invalid-function", "host-function", message, {
    context: { name },
  });
}

function is_string_array(value: unknown): value is readonly string[] {
  return Array.isArray(value) && value.every((entry) => typeof entry === "string");
}

/** A copy that later changes to the caller's object cannot alter. */
function frozen_metadata(metadata: FormulaFunctionMetadata): FormulaFunctionMetadata {
  if (typeof metadata !== "object" || metadata === null) {
    throw invalidFunction(
      errorMessage("host-function-metadata-not-object", "Function metadata must be an object"),
      "",
    );
  }

  const name = typeof metadata.name === "string" ? metadata.name : "";
  if (!FUNCTION_NAME.test(name)) {
    throw invalidFunction(
      errorMessage(
        "host-function-name-invalid",
        "Function name must start with a letter or _ and use letters, digits, _ or .",
      ),
      name,
    );
  }
  if (typeof metadata.description !== "string" || typeof metadata.returnKind !== "string") {
    throw invalidFunction(
      errorMessage(
        "host-function-description-invalid",
        "Function description and returnKind must be strings",
      ),
      name,
    );
  }
  if (!Array.isArray(metadata.arguments)) {
    throw invalidFunction(
      errorMessage("host-function-arguments-not-array", "Function arguments must be an array"),
      name,
    );
  }
  if (metadata.examples !== undefined && !is_string_array(metadata.examples)) {
    throw invalidFunction(
      errorMessage("host-function-examples-invalid", "Function examples must be strings"),
      name,
    );
  }

  const arguments_metadata = metadata.arguments.map((argument) => {
    if (typeof argument?.name !== "string" || !is_string_array(argument.types)) {
      throw invalidFunction(
        errorMessage(
          "host-function-argument-invalid",
          "Each argument needs a name and a types array",
        ),
        name,
      );
    }

    return Object.freeze({
      name: argument.name,
      types: Object.freeze([...argument.types]),
      optional: argument.optional === true,
      repeating: argument.repeating === true,
    });
  });

  return Object.freeze({
    name: name.toUpperCase(),
    description: metadata.description,
    ...(typeof metadata.category === "string" ? { category: metadata.category } : {}),
    arguments: Object.freeze(arguments_metadata),
    returnKind: metadata.returnKind,
    examples: Object.freeze([...(metadata.examples ?? [])]),
    volatile: metadata.volatile === true,
  });
}

/**
 * Host functions of one store. The registry keeps them in JavaScript, because
 * the WASM store that calls them can be replaced: when engine memory is
 * released (`restore`, then `adopt`) and when the store takes over another
 * workbook (`moveTo`).
 */
export class HostFunctionRegistry implements HostFunctionHooks {
  private readonly entries = new Map<string, HostFunctionEntry>();
  private running_calls = 0;
  private wasm: CellStore | undefined;
  private sheets: SheetRegistry | undefined;
  /** The async calls of the store's host functions. */
  readonly calls: AsyncCalls;

  /** `host` recalculates and reads the store. */
  constructor(host: AsyncCallHost) {
    this.calls = new AsyncCalls(host);
  }

  /**
   * A host function runs inside recalculation, while the engine store is
   * busy. A change at that point could update the JavaScript document state
   * and then fail in the engine. A read that reaches the busy engine object
   * fails in a way that leaves the object unable to be freed. So every store
   * call that can reach the engine refuses before it starts.
   */
  assertIdle(): void {
    if (this.running_calls === 0) return;

    throw new SheetwriteError(
      "blocked",
      "host-function",
      errorMessage(
        "host-function-store-busy",
        "A formula function cannot use the store while formulas calculate",
      ),
    );
  }

  /** Later registrations change `wasm`; the engine calls this once `wasm` is live. */
  adopt(wasm: CellStore, sheets: SheetRegistry): void {
    this.wasm = wasm;
    this.sheets = sheets;
  }

  /** The store shows another workbook: async calls that no cell of it waits for stop. */
  moveTo(wasm: CellStore, sheets: SheetRegistry): void {
    this.restore(wasm);
    this.adopt(wasm, sheets);
    this.calls.afterChange();
  }

  /**
   * Registers every host function on a replacement WASM store without
   * recalculating: it already holds the calculated values, and a
   * recalculation would draw new values for volatile formulas.
   */
  restore(wasm: CellStore): void {
    if (this.entries.size === 0) return;

    for (const { metadata, call } of this.entries.values()) {
      if (!wasm.setHostFunction(metadata.name, call, metadata.volatile === true, false)) {
        throw invalidFunction(
          errorMessage(
            "host-function-refused-on-restore",
            "The replacement engine refused a registered function",
          ),
          metadata.name,
        );
      }
    }
  }

  register(metadata: FormulaFunctionMetadata, implementation: HostImplementation): void {
    const frozen = frozen_metadata(metadata);
    if (typeof implementation.run !== "function") {
      throw invalidFunction(
        errorMessage(
          "host-function-implementation-invalid",
          "Function implementation must be a function",
        ),
        frozen.name,
      );
    }

    const call = hostCall(implementation, {
      name: frozen.name,
      volatile: frozen.volatile === true,
      calls: this.calls,
      sheetId: (handle) => this.sheets?.idsByHandle[handle],
      onCall: (running) => {
        noteHostFunction(running);
        this.running_calls += running ? 1 : -1;
      },
    });
    if (!this.adopted().setHostFunction(frozen.name, call, frozen.volatile === true, true)) {
      throw invalidFunction(
        errorMessage(
          "host-function-name-refused",
          "Function name is a built-in function, a cell reference, or not a function name",
        ),
        frozen.name,
      );
    }

    this.entries.set(frozen.name, { metadata: frozen, call });
  }

  unregister(name: string): boolean {
    const key = name.toUpperCase();
    if (!this.entries.delete(key)) return false;

    return this.adopted().setHostFunction(key, undefined, false, true);
  }

  /** Host function metadata in registration order. */
  metadata(): FormulaFunctionMetadata[] {
    return [...this.entries.values()].map((entry) => entry.metadata);
  }

  dispose(): void {
    this.calls.dispose();
  }

  private adopted(): CellStore {
    if (this.wasm === undefined) {
      throw new SheetwriteError(
        "unavailable",
        "host-function",
        errorMessage("host-function-registry-no-engine", "The registry has no engine"),
      );
    }

    return this.wasm;
  }
}
