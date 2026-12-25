// Decides which functions of the full engine each family module gets, from binaryen's call graph
// (`wasm-opt --print-call-graph`) and the rules in packages/wasm/families.json.
//
// A family starts at its entries: the evaluator hooks of its `FAMILIES` rows, named
// `eval::analysis::FAMILIES::<rust family>_<kind>::<hook>` by the hook macros, the functions
// its rules name, and the closures its own code creates. The engine asks whether a family is
// resident before it calls an entry. A family takes every function only its entries reach; the
// primary keeps everything an export or a table entry reaches without crossing an entry, so no
// call the engine makes before a family arrives meets a placeholder.
//
// Of what the primary would keep, it keeps the functions that recorded jobs ran
// (packages/wasm/recorded-functions.txt). The others go to `rest`, which the loader fetches
// with the primary and installs before an app can call the engine.

/** How packages/wasm/families.json describes one family. */
interface FamilyRule {
  /** Rust module paths whose evaluator hooks and closures belong to the family. */
  paths: string[];
  /** Name patterns of entries the engine guards itself, such as `settle_pivots_family$`. */
  entries?: string[];
  /** Families the loader loads with this one, whose code this one calls directly. */
  requires?: string[];
  /**
   * Name patterns of small primary functions that the family's code calls once per row or
   * value. The family gets its own copy of each, so those calls stay inside its module: a call
   * into the primary module costs about 25 instructions more and can't be inlined.
   */
  copies?: string[];
}

export type FamilyRules = Record<string, FamilyRule>;

/** The module of the functions that no recorded job ran and no family owns. */
export const REST = "rest";

/**
 * Each family's bit in the engine's resident and pending masks: its place in
 * families.json, so two families can't share one. {@link REST} has the one after them.
 */
export function familyBits(rules: FamilyRules): ReadonlyMap<string, number> {
  const names = [...Object.keys(rules), REST];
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
 * The functions of each family, the functions no single family owns, and the primary
 * functions that families keep a copy of, with the families that copy each.
 */
export interface FamilyManifest {
  families: Map<string, string[]>;
  shared: Map<string, string[]>;
  copied: Map<string, string[]>;
}

/** The functions that the loader calls to install a module, so none of them can wait for one. */
const LOADER_CALLS = /^__wbindgen_(?:start|malloc)$|^sheetwrite_wasm::loaded_modules::\w+$/u;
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
export function readableName(name: string): string {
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
  const readable = readableName(name);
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
    const rust_family = EVALUATOR_HOOK.exec(readableName(name))?.[1];
    if (rust_family === undefined) continue;
    const family = family_of_path(`eval::analysis::${rust_family}::`, rules);
    if (family === undefined) throw new Error(`No family module for hook ${name}`);
    entries.set(name, family);
  }

  for (const [family, rule] of Object.entries(rules)) {
    const patterns = (rule.entries ?? []).map((pattern) => new RegExp(pattern, "u"));
    for (const name of graph.defined) {
      if (patterns.some((pattern) => pattern.test(readableName(name)))) entries.set(name, family);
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
    const key = readableName(name);
    by_readable.set(key, [...(by_readable.get(key) ?? []), name]);
  }

  const entries = new Map<string, string>();
  for (const name of graph.table) {
    const family = family_of_path(name, rules);
    if (family === undefined) continue;
    const readable = readableName(name);
    const parents = [readable, readable.slice(1)]
      .map((text) => CLOSURE_PARENT.exec(text)?.[1])
      .flatMap((parent) => (parent === undefined ? [] : (by_readable.get(parent) ?? [])));
    if (parents.length > 0 && parents.every((parent) => !primary.has(parent))) {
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

/**
 * Fails when engine code calls into a module that may be missing and that it can't ask for.
 * Only the host enters such a module, through its exports, after it has loaded it. Otherwise
 * an edit could stop halfway.
 */
function check_calls_into_unasked(
  graph: CallGraph,
  rules: FamilyRules,
  asked: ReadonlySet<string>,
  owner_of: (name: string) => string | undefined,
): void {
  for (const [caller, callees] of graph.callees) {
    const from = owner_of(caller);
    for (const callee of callees) {
      const into = owner_of(callee);
      if (into === undefined || into === from || asked.has(into)) continue;
      if (from !== undefined && rules[from]?.requires?.includes(into)) continue;
      throw new Error(
        `${readableName(caller)} (${from ?? "primary"}) calls ${readableName(callee)} in the module ${into}, which the engine can't ask for. Leave it in the primary, or add ${into} to families.rs and ask before the call.`,
      );
    }
  }
}

/**
 * The manifest of the engine whose call graph is `dot`. `asked` are the families that the engine
 * asks for before it calls them. `recorded` has the {@link readableName}s of the functions that
 * recorded jobs ran.
 */
export function familyManifest(
  dot: string,
  rules: FamilyRules,
  asked: ReadonlySet<string>,
  recorded: ReadonlySet<string>,
): FamilyManifest {
  const graph = parse_call_graph(dot);
  const primary_of = (stops: Map<string, string>): Set<string> => {
    const roots = [...graph.exported, ...graph.table].filter((name) => !stops.has(name));
    return reachable(graph, roots, new Set(stops.keys()));
  };
  const guarded = guarded_entries(graph, rules);
  const entries = new Map([...guarded, ...closure_entries(graph, rules, primary_of(guarded))]);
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
  const owners = new Map(
    [...manifest.families].flatMap(([family, names]) => names.map((name) => [name, family])),
  );
  check_calls_into_unasked(graph, rules, asked, (name) => owners.get(name));
  copy_primary_callees(graph, rules, primary, manifest);

  const rest = [...primary].filter(
    (name) =>
      !recorded.has(readableName(name)) &&
      !LOADER_CALLS.test(readableName(name)) &&
      !manifest.copied.has(name),
  );
  if (rest.length > 0) manifest.families.set(REST, rest);
  return manifest;
}

/**
 * Records the primary functions each family copies: those its `copies` patterns name that its
 * own functions call. A pattern that names no such function fails, as a stale rule would
 * otherwise go unnoticed.
 */
function copy_primary_callees(
  graph: CallGraph,
  rules: FamilyRules,
  primary: Set<string>,
  manifest: FamilyManifest,
): void {
  for (const [family, rule] of Object.entries(rules)) {
    const called = new Set(
      (manifest.families.get(family) ?? []).flatMap((name) => [...(graph.callees.get(name) ?? [])]),
    );
    for (const pattern of rule.copies ?? []) {
      const matcher = new RegExp(pattern, "u");
      const names = [...called].filter(
        (name) => primary.has(name) && matcher.test(readableName(name)),
      );
      if (names.length === 0) {
        throw new Error(`${family} copies ${pattern}, which none of its functions calls`);
      }
      for (const name of names) {
        manifest.copied.set(name, [...(manifest.copied.get(name) ?? []), family]);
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
