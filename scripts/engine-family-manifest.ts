// Decides which functions of the full engine each family module gets, from binaryen's call graph
// (`wasm-opt --print-call-graph`) and the rules in packages/wasm/families.json.
//
// A family starts at its entries: the evaluator hooks of its `FAMILIES` rows, named
// `eval::analysis::FAMILIES::<rust family>_<kind>::<hook>` by the hook macros, the functions
// its rules name, and the closures its own code creates. The engine asks whether a family is
// resident before it calls an entry. A family takes every function only its entries reach; the
// primary keeps everything an export or a table entry reaches without crossing an entry, so no
// call the engine makes before a family arrives meets a placeholder.

/** How packages/wasm/families.json describes one family. */
interface FamilyRule {
  /** Rust module paths whose evaluator hooks and closures belong to the family. */
  paths: string[];
  /** Name patterns of entries the engine guards itself, such as `settle_pivots_family$`. */
  entries?: string[];
  /** Families the loader loads with this one, whose code this one calls directly. */
  requires?: string[];
}

export type FamilyRules = Record<string, FamilyRule>;

/**
 * Each family's bit in the engine's resident and pending masks: its place in
 * families.json, so two families can't share one.
 */
export function familyBits(rules: FamilyRules): ReadonlyMap<string, number> {
  const names = Object.keys(rules);
  if (names.length > MASK_BITS) {
    throw new Error(`families.json has ${names.length} families; the masks have ${MASK_BITS} bits`);
  }

  return new Map(names.map((name, place) => [name, place]));
}

interface CallGraph {
  defined: Set<string>;
  exported: Set<string>;
  table: Set<string>;
  callees: Map<string, Set<string>>;
}

/**
 * The functions of each family, the functions no single family owns, and the small functions
 * of other modules that families keep a copy of, with the families that copy each.
 */
export interface FamilyManifest {
  families: Map<string, string[]>;
  shared: Map<string, string[]>;
  copied: Map<string, string[]>;
}

/**
 * A family gets its own copy of the functions up to this size that it calls in another module.
 * A call into another module costs about 25 instructions more and can't be inlined, which a
 * function that runs once per value can't bear: without copies of the reads of one cell and of
 * `memcmp`, looking up texts was up to 37% slower.
 */
const COPIED_FUNCTION_BYTES = 700;

/** The bits of the engine's family masks, two `u32`s. */
const MASK_BITS = 32;

const NODE_LINE = /^\s*"((?:[^"\\]|\\.)*)" \[style="([^"]*)"(?:, fillcolor="([^"]*)")?\];/u;
const EDGE_LINE = /^\s*"((?:[^"\\]|\\.)*)" -> "((?:[^"\\]|\\.)*)"; \/\/ call/u;
const EVALUATOR_HOOK =
  /^eval::analysis::FAMILIES::(\w+)_(?:scalar|ast|array)::(?:evaluate|shape|bound)$/u;
const CLOSURE_PARENT = /^(.*?)::\{closure#\d+\}/u;

/**
 * A name without crate disambiguators and the engine crate's prefix, as the rules spell it.
 * A disambiguator is up to 16 hex digits: the v0 mangling drops leading zeros.
 */
function readable_name(name: string): string {
  return name.replaceAll(/\[[0-9a-f]{1,16}\]/gu, "").replaceAll("sheetwrite_engine::", "");
}

function parse_call_graph(dot: string): CallGraph {
  const graph: CallGraph = {
    defined: new Set(),
    exported: new Set(),
    table: new Set(),
    callees: new Map(),
  };
  for (const line of dot.split("\n")) {
    const edge = EDGE_LINE.exec(line);
    if (edge?.[1] !== undefined && edge[2] !== undefined) {
      const callees = graph.callees.get(edge[1]) ?? new Set();
      callees.add(edge[2]);
      graph.callees.set(edge[1], callees);
      continue;
    }

    const node = NODE_LINE.exec(line);
    if (node?.[1] === undefined) continue;
    const [, name, style, color] = node;
    if (style === "filled, rounded") graph.table.add(name);
    else if (color === "gray") graph.exported.add(name);
    else if (color === "white") graph.defined.add(name);
  }
  // An exported function is defined too; the graph lists it once, as an export.
  for (const name of graph.exported) graph.defined.add(name);
  return graph;
}

function family_of_path(name: string, rules: FamilyRules): string | undefined {
  const readable = readable_name(name);
  return Object.keys(rules).find((family) =>
    rules[family]?.paths.some((path) => readable.includes(path)),
  );
}

function reachable(graph: CallGraph, roots: Iterable<string>, stop: Set<string>): Set<string> {
  const seen = new Set<string>();
  const queue = [...roots].filter((name) => !stop.has(name));
  for (const name of queue) seen.add(name);
  for (let name = queue.pop(); name !== undefined; name = queue.pop()) {
    for (const callee of graph.callees.get(name) ?? []) {
      if (seen.has(callee) || stop.has(callee) || !graph.defined.has(callee)) continue;
      seen.add(callee);
      queue.push(callee);
    }
  }
  return seen;
}

/** The evaluator hooks and the functions the rules name, with their families. */
function guarded_entries(graph: CallGraph, rules: FamilyRules): Map<string, string> {
  const entries = new Map<string, string>();
  for (const name of graph.table) {
    const rust_family = EVALUATOR_HOOK.exec(readable_name(name))?.[1];
    if (rust_family === undefined) continue;
    const family = family_of_path(`eval::analysis::${rust_family}::`, rules);
    if (family === undefined) throw new Error(`No family module for hook ${name}`);
    entries.set(name, family);
  }

  for (const [family, rule] of Object.entries(rules)) {
    const patterns = (rule.entries ?? []).map((pattern) => new RegExp(pattern, "u"));
    for (const name of graph.defined) {
      if (patterns.some((pattern) => pattern.test(readable_name(name)))) entries.set(name, family);
    }
  }
  return entries;
}

/**
 * Table entries of family code (closures and their vtable shims) whose parent function belongs
 * to the family: only the family creates the pointer, so only a resident family calls it. A
 * closure the primary creates, such as an AST walker's callback, stays in the primary.
 */
function closure_entries(
  graph: CallGraph,
  rules: FamilyRules,
  primary: Set<string>,
): Map<string, string> {
  const by_readable = new Map<string, string[]>();
  for (const name of graph.defined) {
    const key = readable_name(name);
    by_readable.set(key, [...(by_readable.get(key) ?? []), name]);
  }

  const entries = new Map<string, string>();
  for (const name of graph.table) {
    const family = family_of_path(name, rules);
    if (family === undefined) continue;
    const readable = readable_name(name);
    const parents = [readable, readable.slice(1)]
      .map((text) => CLOSURE_PARENT.exec(text)?.[1])
      .flatMap((parent) => (parent === undefined ? [] : (by_readable.get(parent) ?? [])));
    // The maker of a closure without a parent was merged into another function.
    if ((parents.length > 0 || family === "calculation") && parents.every((parent) => !primary.has(parent))) {
      entries.set(name, family);
    }
  }
  return entries;
}

/**
 * The family that every family in `families` either is or requires, if there is one. One of
 * them comes before one that all of them only require.
 */
function common_owner(families: Set<string>, rules: FamilyRules): string | undefined {
  return [...families, ...Object.keys(rules)].find((candidate) =>
    [...families].every(
      (family) => family === candidate || (rules[family]?.requires ?? []).includes(candidate),
    ),
  );
}

export function familyManifest(
  dot: string,
  rules: FamilyRules,
  sizes: ReadonlyMap<string, number>,
): FamilyManifest {
  const graph = parse_call_graph(dot);
  const primary_of = (stops: Map<string, string>): Set<string> => {
    const roots = [...graph.exported, ...graph.table].filter((name) => !stops.has(name));
    return reachable(graph, roots, new Set(stops.keys()));
  };
  const guarded = guarded_entries(graph, rules);
  const entries = new Map([...closure_entries(graph, rules, primary_of(guarded)), ...guarded]);
  const primary = primary_of(entries);

  // A walk stops at another family's entry: that call is guarded, and the entry's code
  // belongs to its own family.
  const reached = new Map<string, Set<string>>();
  for (const [entry, family] of entries) {
    const others = new Set(
      [...entries].filter(([, owner]) => owner !== family).map(([name]) => name),
    );
    for (const name of reachable(graph, [entry], others)) {
      if (primary.has(name)) continue;
      const families = reached.get(name) ?? new Set();
      families.add(family);
      reached.set(name, families);
    }
  }

  // A function several families reach goes to the one the others require; otherwise it stays
  // in the primary, since a family cannot call into another that may not be resident.
  const manifest: FamilyManifest = { families: new Map(), shared: new Map(), copied: new Map() };
  for (const [name, families] of reached) {
    const owner = common_owner(families, rules);
    if (owner === undefined) {
      manifest.shared.set(name, [...families]);
      continue;
    }
    manifest.families.set(owner, [...(manifest.families.get(owner) ?? []), name]);
  }
  // A family without functions means its rules matched no name: the engine would wait for a
  // module that computes nothing.
  const empty = Object.keys(rules).filter((family) => !manifest.families.has(family));
  if (empty.length > 0) throw new Error(`no functions match the families ${empty.join(", ")}`);
  copy_small_callees(graph, sizes, manifest);
  return manifest;
}

/**
 * Records the small functions of other modules that each family copies: those its own functions
 * and its copies call.
 */
function copy_small_callees(
  graph: CallGraph,
  sizes: ReadonlyMap<string, number>,
  manifest: FamilyManifest,
): void {
  for (const [family, names] of manifest.families) {
    const inside = new Set(names);
    // Grows while it is walked: a copy brings calls of its own.
    for (const name of inside) {
      for (const callee of graph.callees.get(name) ?? []) {
        const size = sizes.get(callee);
        if (size === undefined || size > COPIED_FUNCTION_BYTES) continue;
        if (inside.has(callee) || manifest.shared.has(callee)) continue;

        inside.add(callee);
        manifest.copied.set(callee, [...(manifest.copied.get(callee) ?? []), family]);
      }
    }
  }
}

/** The manifest in wasm-split's `--manifest` format: each module's name, then its functions. */
export function manifestText(manifest: FamilyManifest): string {
  return [...manifest.families]
    .map(([family, names]) => `${family}\n${[...names].sort().join("\n")}\n`)
    .join("\n");
}
