import {
  KIND_FUNCTION,
  readImportDescriptor,
  Reader,
  SECTION_CODE,
  SECTION_CUSTOM,
  SECTION_IMPORT,
  sections,
  WASM_HEADER,
} from "./wasm-binary.js";

// JavaScriptCore does not optimize WebAssembly functions above 100,000 bytes:
// https://github.com/WebKit/WebKit/blob/main/Source/JavaScriptCore/runtime/OptionsList.h
// maximumOMGCandidateCost. A 75,000-byte budget leaves 25,000 bytes of safety
// margin and room above the current largest engine function (55,441 bytes).
export const WASM_FUNCTION_BUDGET_BYTES = 75_000;

const TOP_FUNCTION_COUNT = 10;
const NAME_FUNCTIONS = 1;

interface WasmFunctionSize {
  readonly name: string;
  readonly bytes: number;
}

function count_imported_functions(reader: Reader): number {
  let functions = 0;
  const count = reader.u32();
  for (let i = 0; i < count; i++) {
    reader.string();
    reader.string();
    if (readImportDescriptor(reader).kind === KIND_FUNCTION) functions++;
  }
  return functions;
}

function read_function_names(reader: Reader, names: Map<number, string>): void {
  while (!reader.done) {
    const kind = reader.byte();
    const subsection = new Reader(reader.take(reader.u32()));
    if (kind !== NAME_FUNCTIONS) continue;

    const count = subsection.u32();
    for (let i = 0; i < count; i++) {
      const index = subsection.u32();
      names.set(index, subsection.string());
    }
  }
}

/** The functions `bytes` defines, in order, and the module without its names. */
export function namedFunctions(bytes: Uint8Array): {
  wasm: Uint8Array;
  functions: readonly WasmFunctionSize[];
} {
  let imported_functions = 0;
  const body_sizes: number[] = [];
  const names = new Map<number, string>();
  const published_sections: Uint8Array[] = [WASM_HEADER];
  for (const { kind, body, encoded } of sections(bytes)) {
    if (kind === SECTION_CUSTOM && body.string() === "name") {
      read_function_names(body, names);
      continue;
    }

    published_sections.push(encoded);
    if (kind === SECTION_IMPORT) {
      imported_functions = count_imported_functions(body);
    } else if (kind === SECTION_CODE) {
      const count = body.u32();
      for (let i = 0; i < count; i++) {
        const size = body.u32();
        body_sizes.push(size);
        body.take(size);
      }
    }
  }

  if (body_sizes.length === 0) throw new Error("Engine WASM contains no function bodies");

  const functions = body_sizes.map((size, index) => {
    const name = names.get(imported_functions + index);
    if (!name) {
      throw new Error(
        "Engine WASM is missing function names; keep wasm-opt -g before finalization",
      );
    }
    return { name, bytes: size };
  });

  return { wasm: Buffer.concat(published_sections), functions };
}

/**
 * Check the exact optimized bodies before names are removed for publication.
 * Keeping the names through wasm-opt avoids a second optimization pipeline
 * whose functions would need to be matched back to the shipped artifact.
 */
export function checkWasmFunctionSizes(bytes: Uint8Array): {
  wasm: Uint8Array;
  largestFunctions: readonly WasmFunctionSize[];
} {
  const named = namedFunctions(bytes);
  const functions = named.functions
    .map(({ name, bytes: size }) => ({
      name: name
        .replace(/\[[0-9a-f]{8,16}\]|::h[0-9a-f]{16}/g, "")
        .replaceAll("sheetwrite_engine::", ""),
      bytes: size,
    }))
    .sort((left, right) => right.bytes - left.bytes);

  const oversized = functions.filter((entry) => entry.bytes > WASM_FUNCTION_BUDGET_BYTES);
  if (oversized.length > 0) {
    throw new Error(
      [
        `WASM function budget exceeded (${WASM_FUNCTION_BUDGET_BYTES.toLocaleString("en-US")} bytes):`,
        ...oversized.map(
          (entry) => `  ${entry.name}: ${entry.bytes.toLocaleString("en-US")} bytes`,
        ),
        "Split evaluator work into #[inline(never)] *_family handlers and keep wasm-opt --no-inline=*_family before -O3.",
        "Do not raise the budget toward JavaScriptCore's 100,000-byte optimizing-compiler limit.",
      ].join("\n"),
    );
  }

  return { wasm: named.wasm, largestFunctions: functions.slice(0, TOP_FUNCTION_COUNT) };
}

/** Fails when a function of `full` is in none of its `parts`, so splitting has lost it. */
export function assertEveryFunction(full: Uint8Array, parts: readonly Uint8Array[]): void {
  const left = new Map<string, number>();
  for (const { name } of parts.flatMap((part) => namedFunctions(part).functions)) {
    left.set(name, (left.get(name) ?? 0) + 1);
  }

  const lost = namedFunctions(full).functions.filter(({ name }) => {
    const count = left.get(name) ?? 0;
    left.set(name, count - 1);
    return count <= 0;
  });
  if (lost.length > 0) {
    throw new Error(
      `The split engine lost ${lost.length} functions: ${lost.map(({ name }) => name).join(", ")}`,
    );
  }
}
