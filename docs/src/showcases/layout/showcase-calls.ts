import publicApi from "@docs/generated/public-api.json" with { type: "json" };

import {
  type ApiManifestShape,
  apiMemberReferences,
  apiReferenceRoutes,
  apiSymbolPreviews,
  type MemberReference,
} from "../../lib/api-reference-routes.js";
import { resolveHoverPrelude } from "../../lib/hover-preludes.js";

/*
 * The Sheetwrite calls a showcase snippet makes, for the aside beside its
 * code: each call's API reference page and the first sentence of its docs.
 * The API manifest decides what counts. A plain call (`createGrid(`,
 * `new SyncCoordinator(`) must name a public export. A method call must name a
 * documented member, called on a Sheetwrite object: the grid, an export such
 * as `HistoryArchive`, or a name the snippet binds to a Sheetwrite call or
 * type. So `document.createElement(` and `Math.max(` are never listed, with no
 * list of browser globals to keep up to date.
 *
 * Server only: the showcase page renders on the server, and client bundles,
 * which never call `showcaseCalls`, leave the manifest out.
 */

/** One call listed beside a showcase's code. */
export interface ShowcaseCall {
  /** The call as the snippet writes it: `initSheetwrite`, `grid.setPivot`. */
  readonly label: string;
  /** The Sheetwrite symbol it names; code tokens carry it as `data-sw-symbol`. */
  readonly symbol: string;
  readonly href?: string;
  /** One sentence: what the call does. */
  readonly summary?: string;
}

/** At most this many calls are listed beside the code. */
const LISTED_CALLS = 8;
/** A string or a comment. Strings are matched so a `//` inside one starts no comment. */
const STRING_OR_COMMENT = /"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|\/\/[^\n]*|\/\*[\s\S]*?\*\//g;
/**
 * A call: `new` or not, the receiver chain, and the called name, as in
 * `grid.store.getCell(` or `sync?.flush(`. A name after the dot of a call
 * result, such as `load().then(`, has no receiver to resolve and is skipped.
 */
const CALL = /(?<![\w$]|\.\s*)(new\s+)?((?:[A-Za-z_$][\w$]*\s*\??\.\s*)*)([A-Za-z_$][\w$]*)\s*\(/g;
/** `name = [await] [new] callee(` or `{ a, b: c } = callee(`, typed or not. */
const ASSIGNED =
  /([A-Za-z_$][\w$]*|\{[^{}]*\})\s*(?::[^=;\n]*)?=\s*(?:await\s+)?(new\s+)?([A-Za-z_$][\w$]*(?:\s*\??\.\s*[A-Za-z_$][\w$]*)*)\s*\(/g;
/** `name: Type`: a variable or parameter of a named type, not an array or generic of it. */
const TYPED = /([A-Za-z_$][\w$]*)\??\s*:\s*([A-Z][\w$]*)\b(?!\s*[[.<])/g;
/** A function or class the snippet declares itself, which shadows a public name. */
const DECLARED = /\b(?:function|class)\s+([A-Za-z_$][\w$]*)/g;
/** The type a function signature returns, unwrapped from a `Promise`. */
const RETURNED = /\)\s*:\s*(?:Promise<)?([A-Z][\w$]*)[^()]*$/;
/** The `.` or `?.` between the names of a chain. */
const CHAIN_DOT = /\s*\??\.\s*/;

const manifest = publicApi as ApiManifestShape;
let index:
  | {
      readonly routes: ReturnType<typeof apiReferenceRoutes>;
      readonly previews: ReturnType<typeof apiSymbolPreviews>;
      readonly members: ReturnType<typeof apiMemberReferences>;
    }
  | undefined;

/** Built on first use, so a bundle that never calls `showcaseCalls` drops the manifest. */
function api_index(): NonNullable<typeof index> {
  index ??= {
    routes: apiReferenceRoutes(manifest),
    previews: apiSymbolPreviews(manifest),
    members: apiMemberReferences(manifest),
  };
  return index;
}

/** The first sentence of a doc comment, with `{@link X}` written as `X`. */
function first_sentence(documentation: string | undefined): string | undefined {
  const lead = documentation
    ?.split(/\n\s*\n|\n@/)[0]
    ?.replace(/\{@link(?:code|plain)?\s+([^}|\s]+)(?:[\s|][^}]*)?\}/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
  if (!lead) return undefined;
  return /^[\s\S]*?[.!?](?=\s|$)/.exec(lead)?.[0] ?? lead;
}

/** The names a binding target declares: `x`, or `a` and `c` from `{ a, b: c }`. */
function bound_names(target: string): string[] {
  if (!target.startsWith("{")) return [target];
  return target
    .slice(1, -1)
    .split(",")
    .map((part) => part.split(":").at(-1)?.trim() ?? "")
    .filter((name) => /^[A-Za-z_$][\w$]*$/.test(name));
}

/** What a call chain resolves to in the manifest. */
interface ResolvedCall {
  /** The member's docs, for a method call; an export call has none. */
  readonly member?: MemberReference;
  /** The Sheetwrite type the call returns, when the manifest tells. */
  readonly returns?: string;
}

/** A Sheetwrite call found in a snippet, before it is described. */
interface FoundCall {
  readonly label: string;
  readonly symbol: string;
  readonly member?: MemberReference;
  /** A constructor or a `create*` factory: it builds a piece the example then uses. */
  readonly builds: boolean;
}

/** What the code around a snippet tells about its calls. */
export interface ShowcaseCallContext {
  /** The hover prelude the snippet's fence names: it declares `adapter`, `sync` and the like. */
  readonly prelude?: string | undefined;
  /**
   * What a call does in this example, by the call as written, in place of
   * its API summary.
   */
  readonly notes?: Readonly<Record<string, string>> | undefined;
}

/**
 * The Sheetwrite calls in `code`, in first-use order. When there are more
 * than fit, the calls that only build pieces (constructors and `create*`
 * factories) give way first: an example's point is what it does with them.
 */
export function showcaseCalls(
  code: string,
  { prelude, notes = {} }: ShowcaseCallContext = {},
): ShowcaseCall[] {
  const { routes, previews, members } = api_index();
  const source = code.replace(STRING_OR_COMMENT, (token) => (token.startsWith("/") ? "" : token));
  const declared = new Set(Array.from(source.matchAll(DECLARED), (match) => match[1] ?? ""));
  const is_export = (name: string) => routes.has(name) && !declared.has(name);

  // Sheetwrite objects, by name, with their type where it is known: the grid
  // every showcase has, then names the prelude or the snippet types with a
  // Sheetwrite type.
  const objects = new Map<string, string | undefined>([["grid", "Grid"]]);
  const typed_source =
    prelude === undefined ? source : `${resolveHoverPrelude(prelude)}\n${source}`;
  for (const [, name = "", type = ""] of typed_source.matchAll(TYPED)) {
    if (is_export(type)) objects.set(name, type);
  }

  // A method call needs a Sheetwrite receiver: one that is or ends at the grid
  // (`event.grid.on`), starts at a Sheetwrite object, or is an export
  // (`HistoryArchive.open`). Its owner, when known, picks the member among
  // those sharing its name.
  const resolve = (chain: readonly string[], constructed: boolean): ResolvedCall | undefined => {
    const name = chain.at(-1) ?? "";
    if (chain.length === 1) {
      if (!is_export(name)) return undefined;
      const returns = constructed ? name : RETURNED.exec(previews.get(name)?.signature ?? "")?.[1];
      return { returns: returns !== undefined && is_export(returns) ? returns : undefined };
    }

    const receiver = chain.slice(0, -1);
    const root = receiver[0] ?? "";
    const is_static = receiver.length === 1 && !objects.has(root) && is_export(root);
    if (!receiver.includes("grid") && !objects.has(root) && !is_static) return undefined;
    const owner =
      receiver.at(-1) === "grid"
        ? "Grid"
        : receiver.length === 1
          ? (objects.get(root) ?? (is_static ? root : undefined))
          : undefined;
    const member =
      (owner === undefined ? undefined : members.get(`${owner}.${name}`)) ?? members.get(name);
    // A static factory, such as `HistoryArchive.open`, returns its class.
    return member && { member, returns: is_static ? root : undefined };
  };

  // Names bound to a Sheetwrite call are Sheetwrite objects too, which can
  // bind more names in turn.
  const assignments = Array.from(
    source.matchAll(ASSIGNED),
    ([, target = "", constructed, callee = ""]) => ({
      names: bound_names(target),
      chain: callee.split(CHAIN_DOT),
      constructed: constructed !== undefined,
    }),
  );
  for (let grew = true; grew;) {
    grew = false;
    for (const { names, chain, constructed } of assignments) {
      if (names.every((name) => objects.has(name))) continue;
      const call = resolve(chain, constructed);
      if (!call) continue;
      for (const name of names) if (!objects.has(name)) objects.set(name, call.returns);
      grew = true;
    }
  }

  const found = new Map<string, FoundCall>();
  for (const [, constructed, receiver = "", name = ""] of source.matchAll(CALL)) {
    const chain = [...receiver.split(CHAIN_DOT).filter(Boolean), name];
    const label = chain.join(".");
    if (found.has(label)) continue;
    const call = resolve(chain, constructed !== undefined);
    if (!call) continue;
    found.set(label, {
      label,
      symbol: name,
      member: call.member,
      builds: constructed !== undefined || /^create[A-Z]/.test(name),
    });
  }

  const calls = [...found.values()];
  const listed = new Set(
    [...calls.filter((call) => !call.builds), ...calls.filter((call) => call.builds)].slice(
      0,
      LISTED_CALLS,
    ),
  );
  return calls
    .filter((call) => listed.has(call))
    .map(({ label, symbol, member }) => ({
      label,
      symbol,
      href: member?.route ?? routes.get(symbol),
      summary: notes[label] ?? first_sentence(member ? member.docs : previews.get(symbol)?.docs),
    }));
}
