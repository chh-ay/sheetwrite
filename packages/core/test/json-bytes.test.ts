import { describe, expect, test } from "bun:test";

import { boundedJsonByteLength, JsonByteLengthError, measureJson } from "../src/json-bytes.js";

const ENOUGH_BYTES = 1024;

describe("boundedJsonByteLength", () => {
  test("rejects symbol-keyed fields, which JSON would drop", () => {
    const value = { [Symbol("hidden")]: 1, visible: 1 };

    expect(() => boundedJsonByteLength(value, ENOUGH_BYTES)).toThrow(JsonByteLengthError);
  });
});

describe.each([
  ["from outside", {}],
  ["its caller built", { builtByCaller: true }],
])("measureJson of a value %s", (_name, options) => {
  test.each([
    ["a number", 123_456],
    ["a boolean", false],
    ["an empty array", []],
    ["an empty object", {}],
  ])("refuses %s alone that is longer than the limit", (_kind, value) => {
    const exact = JSON.stringify(value).length;

    expect(measureJson(value, exact - 1, options).issue?.kind).toBe("limit");
    expect(measureJson(value, exact, options)).toEqual({ bytes: exact });
  });
});

describe("measureJson of a value its caller built", () => {
  test("counts a repeated key as JSON.stringify writes it each time", () => {
    // The key holds an escape and a character outside ASCII.
    const value = [{ 'quote"é': 1 }, { 'quote"é': 2 }];
    const exact = new TextEncoder().encode(JSON.stringify(value)).length;

    expect(measureJson(value, ENOUGH_BYTES, { builtByCaller: true })).toEqual({ bytes: exact });
  });

  test("measures a key whole after a smaller limit cut its first count short", () => {
    const value = [{ "cut-short-by-the-first-limit": 1 }, { "cut-short-by-the-first-limit": 2 }];
    const exact = JSON.stringify(value).length;

    for (let limit = 0; limit < exact; limit++) {
      expect(measureJson(value, limit, { builtByCaller: true }).issue?.kind).toBe("limit");
    }
    expect(measureJson(value, exact, { builtByCaller: true })).toEqual({ bytes: exact });
  });

  /** An object that holds itself, beside text that passes `limit` on the second time round. */
  function cycle(text_bytes: number): Record<string, unknown> {
    const value: Record<string, unknown> = { text: "x".repeat(text_bytes) };
    value.self = value;
    return value;
  }

  test.each([
    ["inside the limit", 10, ENOUGH_BYTES],
    ["when going round it passes the limit", 600, ENOUGH_BYTES],
  ])("reports a cycle %s as a cycle", (_name, text_bytes, limit) => {
    const { issue } = measureJson(cycle(text_bytes), limit, { builtByCaller: true });

    expect(issue?.kind).toBe("invalid");
    expect(issue?.segments).toEqual(["self"]);
  });

  test("measures a value nested deeper than a snapshot as JSON.stringify does", () => {
    let value: unknown = 1;
    for (let depth = 0; depth < 200; depth++) value = depth % 2 === 0 ? [value] : { next: value };

    expect(measureJson(value, ENOUGH_BYTES * ENOUGH_BYTES, { builtByCaller: true })).toEqual({
      bytes: JSON.stringify(value).length,
    });
  });
});
