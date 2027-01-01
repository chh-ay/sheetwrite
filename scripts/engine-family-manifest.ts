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
  /**
   * Name patterns of small primary functions that the family's code calls once per row or
   * value. The family gets its own copy of each, so those calls stay inside its module: a call
   * into the primary module costs about 25 instructions more and can't be inlined.
   */
  copies?: string[];
}

export type FamilyRules = Record<string, FamilyRule>;

/** The module of everything that neither the first file nor a family holds. */
export const REST = "rest";

/**
 * What the first file holds: all that these exports reach, and all that these table entries
 * reach, because the call graph doesn't show calls through the table.
 */
export interface FirstFile {
  exports: string[];
  tableEntries: string[];
  /** The functions of the first file that the second has copies of, with those they call. */
  copies: string[];
}

/**
 * Each family's bit in the engine's resident and pending masks: its place in
 * families.json, so two families can't share one.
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

/** The module path of an evaluator hook's family, such as `eval::analysis::finance::`. */
function hook_path(name: string): string | undefined {
  const rust_family = EVALUATOR_HOOK.exec(readable_name(name))?.[1];
  return rust_family === undefined ? undefined : `eval::analysis::${rust_family}::`;
}

/** `(a|b)_family$` as `a_family$` and `b_family$`, so that each name can be asked for alone. */
function alternatives(pattern: string): string[] {
  // The innermost group first. One with a `?` behind it stays, so a wrong name in it isn't noticed.
  const group = /\((?!\?)([^()]*\|[^()]*)\)(?![?*+{])/u.exec(pattern);
  if (group?.[1] === undefined) return [pattern];
  const before = pattern.slice(0, group.index);
  const after = pattern.slice(group.index + group[0].length);
  return group[1].split("|").flatMap((part) => alternatives(`${before}${part}${after}`));
}

/**
 * Fails for each path and each name in a rule that finds no function, which would otherwise go into
 * the primary module without a word.
 */
function check_rules_find_functions(graph: CallGraph, rules: FamilyRules): void {
  const functions = [...graph.defined, ...graph.table];
  const names = [...functions.map(readable_name), ...functions.flatMap((n) => hook_path(n) ?? [])];
  const stale = Object.entries(rules).flatMap(([family, rule]) =>
    [
      ...rule.paths.filter((path) => !names.some((name) => name.includes(path))),
      ...(rule.entries ?? []).flatMap(alternatives).filter((pattern) => {
        const matcher = new RegExp(pattern, "u");
        return !names.some((name) => matcher.test(name));
      }),
    ].map((rule_text) => `${family}: ${rule_text}`),
  );
  if (stale.length > 0) {
    const lines = [...new Set(stale)].join("\n");
    throw new Error(
      `these names in families.json match no function (renamed, moved or inlined):\n${lines}`,
    );
  }
}

/** The evaluator hooks and the functions the rules name, with their families. */
function guarded_entries(graph: CallGraph, rules: FamilyRules): Map<string, string> {
  const entries = new Map<string, string>();
  for (const name of graph.table) {
    const path = hook_path(name);
    if (path === undefined) continue;
    const family = family_of_path(path, rules);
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
        `${readable_name(caller)} (${from ?? "primary"}) calls ${readable_name(callee)} in the module ${into}, which the engine can't ask for. Leave it in the primary, or add ${into} to families.rs and ask before the call.`,
      );
    }
  }
}

/** The functions of `names` that one of `patterns` finds. Fails for a pattern that finds none. */
function found_by(patterns: readonly string[], names: Iterable<string>): string[] {
  const all = [...names];
  return patterns.flatMap((pattern) => {
    const matcher = new RegExp(pattern, "u");
    const found = all.filter((name) => matcher.test(readable_name(name)));
    if (found.length === 0) throw new Error(`first-file.json: ${pattern} matches no function`);
    return found;
  });
}

/** `asked` are the families that the engine asks for before it calls them. */
export function familyManifest(
  dot: string,
  rules: FamilyRules,
  asked: ReadonlySet<string>,
  first?: FirstFile,
): FamilyManifest {
  const graph = parse_call_graph(dot);
  const primary_of = (stops: Map<string, string>): Set<string> => {
    const roots = [...graph.exported, ...graph.table].filter((name) => !stops.has(name));
    return reachable(graph, roots, new Set(stops.keys()));
  };
  check_rules_find_functions(graph, rules);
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
      manifest.shared.set(name, []);
      continue;
    }
    manifest.families.set(owner, [...(manifest.families.get(owner) ?? []), name]);
  }
  // Each family whose own code calls a shared function gets a copy, and so does one that owns its
  // caller only because others require it.
  const owned = new Set([...graph.defined].filter((name) => !manifest.shared.has(name)));
  for (const [family, names] of manifest.families) {
    const called = names.flatMap((name) => [...(graph.callees.get(name) ?? [])]);
    for (const name of reachable(graph, called, owned)) {
      manifest.shared.get(name)?.push(family);
    }
  }
  // The rules can match only functions that the primary keeps: the engine would wait for a
  // module that computes nothing.
  const empty = Object.keys(rules).filter((family) => !manifest.families.has(family));
  if (empty.length > 0) throw new Error(`no functions match the families ${empty.join(", ")}`);
  const owners = new Map(
    [...manifest.families].flatMap(([family, names]) => names.map((name) => [name, family])),
  );
  check_calls_into_unasked(graph, rules, asked, (name) => owners.get(name));
  copy_primary_callees(graph, rules, primary, manifest);
  if (first !== undefined) {
    const roots = [
      ...found_by(first.exports, graph.exported),
      ...found_by(first.tableEntries, graph.table),
    ];
    const kept = reachable(graph, roots, new Set());
    const rest = [...primary].filter((name) => !kept.has(name));
    manifest.families.set(REST, rest);

    const copies = new Set(found_by(first.copies, kept));
    const callers = [...rest];
    for (const name of callers) {
      for (const callee of graph.callees.get(name) ?? []) {
        if (!copies.delete(callee)) continue;
        manifest.copied.set(callee, [...(manifest.copied.get(callee) ?? []), REST]);
        callers.push(callee);
      }
    }
  }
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
        (name) => primary.has(name) && matcher.test(readable_name(name)),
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
