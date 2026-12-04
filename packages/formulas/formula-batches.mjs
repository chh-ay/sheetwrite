// Plain-value functions for the engine's formula batch calls, which take every
// formula of a batch joined into one string with the UTF-16 end of each. Core
// calls them too. They live apart from `cell-blocks.mjs` because a bundler
// places a module in one chunk: core writes cells in its first load and reads
// XLSX formulas only after the XLSX code loads.

/**
 * The formulas as one string and the UTF-16 end of each, as the engine's
 * formula batch calls take them.
 *
 * @param {readonly string[]} formulas
 */
function joined_sources(formulas) {
  const ends = new Uint32Array(formulas.length);
  let length = 0;
  let position = 0;
  for (const source of formulas) {
    length += source.length;
    ends[position++] = length;
  }
  if (length > 0xffff_ffff) {
    throw new RangeError("Sheetwrite: XLSX formula batch exceeds UTF-16 offset capacity");
  }
  return { joined: formulas.join(""), ends };
}

/**
 * Convert every formula with `convertXlsxFormulas`. Only the changed
 * formulas cross back from WASM; every other one keeps its string.
 *
 * @param {Pick<typeof import("./pkg/sheetwrite_wasm.js"), "convertXlsxFormulas">} engine
 * @param {readonly string[]} formulas
 * @param {boolean} exporting
 * @param {boolean} legacy
 * @returns {string[]}
 */
function convert_formulas(engine, formulas, exporting, legacy) {
  if (formulas.length === 0) return [];

  const { joined, ends } = joined_sources(formulas);
  const indices = new Uint32Array(formulas.length);
  const converted = engine.convertXlsxFormulas(joined, ends, exporting, legacy, indices);

  const results = formulas.slice();
  let index_position = 0;
  for (const source of converted) {
    const index = indices[index_position++];
    if (index === undefined || index >= results.length) {
      throw new Error("Sheetwrite: XLSX formula change has no input source");
    }
    results[index] = source;
  }
  return results;
}

/**
 * The formulas in XLSX spelling, in input order.
 *
 * @param {Pick<typeof import("./pkg/sheetwrite_wasm.js"), "convertXlsxFormulas">} engine
 * @param {readonly string[]} formulas
 * @returns {string[]}
 */
export function formulasToXlsx(engine, formulas) {
  return convert_formulas(engine, formulas, true, false);
}

/**
 * The XLSX formulas in editor spelling, in input order.
 *
 * @param {Pick<typeof import("./pkg/sheetwrite_wasm.js"), "convertXlsxFormulas">} engine
 * @param {readonly string[]} formulas
 * @param {boolean} [legacy] Cell formulas without dynamic-array metadata, read with implicit intersection.
 * @returns {string[]}
 */
export function formulasFromXlsx(engine, formulas, legacy = false) {
  return convert_formulas(engine, formulas, false, legacy);
}

/**
 * The indices of the formulas that Excel must read as dynamic arrays, with `xlsxArrayFormulas`.
 *
 * @param {Pick<typeof import("./pkg/sheetwrite_wasm.js"), "xlsxArrayFormulas">} engine
 * @param {readonly string[]} formulas
 * @returns {Uint32Array}
 */
export function arrayFormulaIndices(engine, formulas) {
  if (formulas.length === 0) return new Uint32Array();
  const { joined, ends } = joined_sources(formulas);
  return engine.xlsxArrayFormulas(joined, ends);
}
