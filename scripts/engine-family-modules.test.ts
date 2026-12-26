import { describe, expect, it } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  assertOwnData,
  familyData,
  familyModule,
  shortenSplitNames,
  withoutRestoreChecks,
} from "./engine-family-modules.js";

/** Frame size of the recursive function below: each call holds this much of the stack. */
const FRAME_BYTES = 64;
/** The family's stack: 16 frames, from the bottom up to the top. */
const STACK_BOTTOM = 70_000;
const STACK_TOP = STACK_BOTTOM + 16 * FRAME_BYTES;
/** The memory just below the stack, which an overflow would write. */
const BELOW_STACK = STACK_BOTTOM - 1_024;
const SENTINEL = 0xab;

/**
 * A family as wasm-split writes it: the primary's memory and stack pointer imported, and a
 * function that allocates a frame, writes into it and calls itself `n` times, as LLVM's
 * prologue and epilogue do.
 */
const RECURSIVE_FAMILY = `(module
 (import "primary" "memory" (memory $0 2))
 (import "primary" "%global" (global $__stack_pointer (mut i32)))
 (func $deep (export "deep") (param $n i32) (result i32)
  (local $frame i32)
  (global.set $__stack_pointer
   (local.tee $frame (i32.sub (global.get $__stack_pointer) (i32.const ${FRAME_BYTES}))))
  (i32.store (local.get $frame) (local.get $n))
  (if (local.get $n)
   (then (drop (call $deep (i32.sub (local.get $n) (i32.const 1))))))
  (global.set $__stack_pointer (i32.add (local.get $frame) (i32.const ${FRAME_BYTES})))
  (i32.load (local.get $frame))))`;

function assembled(text: string): Uint8Array {
  const directory = mkdtempSync(join(tmpdir(), "family-stack-"));
  try {
    writeFileSync(join(directory, "in.wat"), text);
    const run = Bun.spawnSync(
      ["wasm-as", join(directory, "in.wat"), "-o", join(directory, "out.wasm"), "-g"],
      { stderr: "pipe" },
    );
    if (run.exitCode !== 0) throw new Error(run.stderr.toString());
    return readFileSync(join(directory, "out.wasm"));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

describe("shortenSplitNames", () => {
  /** An engine whose only function gives `value`, and a family that calls it. */
  const build = (value: number) => {
    const { primary, families } = shortenSplitNames(
      assembled(
        `(module (table (export "%table") 1 funcref) (func (export "%f") (result i32) (i32.const ${value})))`,
      ),
      new Map([
        [
          "math",
          assembled(
            `(module (import "primary" "%table" (table 1 funcref)) (import "primary" "%f" (func $f (result i32))) (func (export "call") (result i32) (call $f)))`,
          ),
        ],
      ]),
      "%",
      "primary",
    );
    return { primary, family: families.get("math")! };
  };
  const call = (primary: Uint8Array, family: Uint8Array) => {
    const engine = new WebAssembly.Instance(new WebAssembly.Module(Uint8Array.from(primary)));
    const joined = new WebAssembly.Instance(new WebAssembly.Module(Uint8Array.from(family)), {
      primary: engine.exports,
    });
    return (joined.exports.call as () => number)();
  };

  it("lets a family join only the engine of its own build, also where another one would fit", () => {
    const [one, two] = [build(1), build(2)];
    expect(call(one.primary, one.family)).toBe(1);
    expect(() => call(two.primary, one.family)).toThrow(WebAssembly.LinkError);
  });
});

describe("familyData", () => {
  const TABLE = 1_024;
  const OWN = 1_044;
  /** wasm-ld's map lists the address, the load address, the size and the alignment, in hex. */
  const link_map = [
    `     ${TABLE.toString(16)}      ${TABLE.toString(16)}       13     1 miniz.o:(.rodata.ORDER)`,
    `     ${OWN.toString(16)}      ${OWN.toString(16)}        4     1 export.o:(.rodata.OWN)`,
  ].join("\n");
  const reads = (...addresses: string[]) =>
    assembled(
      `(module (import "env" "memory" (memory 1)) (func (export "read") (param i32) (result i32) ${addresses.map((address) => `(drop ${address})`).join(" ")} (i32.const 0)))`,
    );

  it("leaves a table in the primary when a second family reads it through a load's offset", () => {
    const primary = assembled(
      `(module (memory (export "memory") 1) (data (i32.const ${TABLE}) "0123456789abcdefghi") (data (i32.const ${OWN}) "mine") (func))`,
    );
    const moved = familyData(
      link_map,
      primary,
      new Map([
        ["import", reads(`(i32.load8_u offset=${TABLE} (local.get 0))`)],
        [
          "export",
          reads(
            `(i32.load8_u (i32.add (local.get 0) (i32.const ${TABLE})))`,
            `(i32.load8_u offset=${OWN} (local.get 0))`,
          ),
        ],
      ]),
    );

    expect([...moved].map(([family, data]) => [family, data.map(({ offset }) => offset)])).toEqual([
      ["export", [OWN]],
    ]);
  });

  it("stops the build when a module reads what only another one brings", () => {
    const moved = new Map([["export", [{ offset: OWN, bytes: new Uint8Array(4) }]]]);
    const check = (user: string, ...addresses: string[]) =>
      assertOwnData(user, reads(...addresses), moved);
    const by_offset = `(i32.load8_u offset=${OWN + 3} (local.get 0))`;

    check("export", by_offset);
    check("import", `(i32.load8_u offset=${OWN + 4} (local.get 0))`, `(i32.const ${TABLE})`);
    expect(() => check("import", by_offset)).toThrow(`import reads the table at ${OWN + 3}`);
    expect(() => check("", `(i32.const ${OWN})`)).toThrow(`primary reads the table at ${OWN}`);
  });
});

describe("familyModule", () => {
  /**
   * A family's own stack must not grow into the memory below it: a recursion deeper than the
   * stack has to trap. The family is built as the engine's are and given a 16-frame stack;
   * 10 and 15 levels run (twice, so each call gives its frames back), 100 levels trap, and the
   * bytes below the stack keep their sentinel.
   */
  it("traps when a recursion overflows the family's stack and leaves the memory below it alone", () => {
    const memory = new WebAssembly.Memory({ initial: 2 });
    const bytes = new Uint8Array(memory.buffer);
    bytes.fill(SENTINEL, BELOW_STACK, STACK_BOTTOM);
    const family = new WebAssembly.Instance(
      new WebAssembly.Module(familyModule(assembled(RECURSIVE_FAMILY), [])),
      { primary: { memory }, env: { stack_top: STACK_TOP } },
    );
    const exports = family.exports as {
      deep: (levels: number) => number;
      __set_stack_limits: (top: number, bottom: number) => void;
    };
    exports.__set_stack_limits(STACK_TOP, STACK_BOTTOM);

    for (const levels of [10, 15, 10, 15]) expect(exports.deep(levels)).toBe(levels);
    expect(() => exports.deep(100)).toThrow(WebAssembly.RuntimeError);
    expect(bytes.subarray(BELOW_STACK, STACK_BOTTOM).every((byte) => byte === SENTINEL)).toBe(true);
  });
});

describe("withoutRestoreChecks", () => {
  /**
   * A binaryen whose stack check reads differently must fail the build rather than leave a
   * stack pointer write unchecked: a write without a check this recognises throws.
   */
  it("fails on a stack pointer write without a check it recognises", () => {
    const unchecked = [
      " (func $f (param $0 i32)",
      "  (global.set $__stack_pointer",
      "   (local.get $0)",
      "  )",
      " )",
    ].join("\n");
    expect(() => withoutRestoreChecks(unchecked)).toThrow("binaryen's check changed");
  });
});
