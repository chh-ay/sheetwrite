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
 * @param {import("./loader.js").FormulaTables} [tables]
 * @returns {string[]}
 */
function convert_formulas(engine, formulas, exporting, legacy, { names = [], holder = "" } = {}) {
  if (formulas.length === 0) return [];

  const { joined, ends } = joined_sources(formulas);
  const indices = new Uint32Array(formulas.length);
  const converted = engine.convertXlsxFormulas(
    joined,
    ends,
    exporting,
    legacy,
    [...names],
    holder,
    indices,
  );

  return with_changes(formulas, converted, indices);
}

/**
 * `formulas` with each changed formula a batch call returned at the input index the call
 * wrote for it; every other formula keeps its string.
 *
 * @param {readonly string[]} formulas
 * @param {readonly string[]} changed
 * @param {Uint32Array} indices
 * @returns {string[]}
 */
function with_changes(formulas, changed, indices) {
  const results = formulas.slice();
  let index_position = 0;
  for (const source of changed) {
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
 * @param {import("./loader.js").FormulaTables} [tables]
 * @returns {string[]}
 */
export function formulasToXlsx(engine, formulas, tables) {
  return convert_formulas(engine, formulas, true, false, tables);
}

/**
 * The XLSX formulas in editor spelling, in input order.
 *
 * @param {Pick<typeof import("./pkg/sheetwrite_wasm.js"), "convertXlsxFormulas">} engine
 * @param {readonly string[]} formulas
 * @param {boolean} [legacy] Cell formulas without dynamic-array metadata, read with implicit intersection.
 * @param {import("./loader.js").FormulaTables} [tables]
 * @returns {string[]}
 */
export function formulasFromXlsx(engine, formulas, legacy = false, tables) {
  return convert_formulas(engine, formulas, false, legacy, tables);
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

/**
 * The formulas in XLSX spelling and the indices of those that Excel must read as dynamic
 * arrays, from one `exportXlsxFormulas` call: what `formulasToXlsx` and `arrayFormulaIndices`
 * return, with each formula read once.
 *
 * @param {Pick<typeof import("./pkg/sheetwrite_wasm.js"), "exportXlsxFormulas">} engine
 * @param {readonly string[]} formulas
 * @param {import("./loader.js").FormulaTables} [tables]
 * @returns {{ formulas: string[], arrayIndices: Uint32Array }}
 */
export function formulasForXlsxExport(
  engine,
  formulas,
  { names = [], holder = "", definedNames = [] } = {},
) {
  if (formulas.length === 0) return { formulas: [], arrayIndices: new Uint32Array() };

  const { joined, ends } = joined_sources(formulas);
  const indices = new Uint32Array(formulas.length);
  const dynamic = new Uint8Array(formulas.length);
  const changed = engine.exportXlsxFormulas(
    joined,
    ends,
    [...names],
    holder,
    [...definedNames],
    indices,
    dynamic,
  );

  let array_count = 0;
  for (const flag of dynamic) array_count += flag;
  const array_indices = new Uint32Array(array_count);
  let array_position = 0;
  for (let index = 0; index < dynamic.length; index++) {
    if (dynamic[index] === 1) array_indices[array_position++] = index;
  }
  return { formulas: with_changes(formulas, changed, indices), arrayIndices: array_indices };
}
