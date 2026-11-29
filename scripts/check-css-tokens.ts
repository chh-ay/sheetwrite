import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Core's stylesheets take every colour and length from
 * `packages/core/styles/tokens.css`. This check reports a raw value in any
 * other shipped stylesheet: a colour literal, a length in an absolute or font
 * unit, a duration, or a numeric z-index. `0`, `lh`, `cap` and `ex` (the
 * font's metrics, which optical corrections are made of), percentages,
 * viewport units, angles and unitless multipliers stay allowed, as do the
 * conditions of `@media`, `@container` and `@supports`, which cannot read a
 * custom property.
 */

const ROOT = fileURLToPath(new URL("../", import.meta.url));

interface PendingPart {
  readonly file: string;
  readonly from?: string;
  readonly owner: string;
}

/**
 * One set of stylesheets that takes its values from one tokens file: core's,
 * and the docs site's, which follows the same method with the `--sw-` prefix.
 */
export interface StyleRoot {
  /** The directory the file names below are relative to. */
  readonly dir: string;
  readonly tokensFile: string;
  /**
   * Inputs a host or an area sets (the tokens file reads each with its
   * default). Declaring one is how an area changes density or shape, so its
   * value may be raw, such as `--sheetwrite-py: 0.25em`.
   */
  readonly inputs: Readonly<Record<string, true>>;
  /**
   * Stylesheets, or the part of one from a marker on, that an open migration
   * still owns. Each entry goes when its area reads tokens.
   */
  readonly pending: readonly PendingPart[];
  readonly stylesheets: () => string[];
}

/** Every `.css` file under `dir`, relative to it and sorted. */
function css_files(dir: string): string[] {
  return readdirSync(dir, { recursive: true, encoding: "utf8" })
    .filter((name) => name.endsWith(".css"))
    .map((name) => name.split("\\").join("/"))
    .sort();
}

export const CORE_ROOT: StyleRoot = {
  dir: join(ROOT, "packages/core"),
  tokensFile: "styles/tokens.css",
  inputs: {
    "--sheetwrite-font-size": true,
    "--sheetwrite-type-ratio": true,
    "--sheetwrite-py": true,
    "--sheetwrite-px": true,
    "--sheetwrite-radius-policy": true,
    "--sheetwrite-target-fine": true,
    "--sheetwrite-target-dense": true,
    "--sheetwrite-target-coarse": true,
  },
  pending: [
    { file: "styles/ribbon.css", from: "/* Popups live under the grid host", owner: "menus" },
    { file: "styles/context-menu.css", owner: "menus" },
    { file: "styles/formula-help.css", owner: "menus" },
    { file: "styles/panels.css", owner: "panels and dialogs" },
    { file: "styles/grid.css", from: "/* Modal dialogs", owner: "panels and dialogs" },
  ],
  stylesheets: () => [
    "styles.css",
    "shell.css",
    ...css_files(join(ROOT, "packages/core/styles")).map((name) => `styles/${name}`),
  ],
};

/** The docs site's own sheets: its controls read tokens; its showcase and
 * landing art still carry their own measures. */
const DOCS_ART = "docs: showcase, landing and figure art";
const DOCS_PAGES = "docs: page-specific layouts";

export const DOCS_ROOT: StyleRoot = {
  dir: join(ROOT, "docs/src"),
  tokensFile: "styles/tokens.css",
  inputs: {
    "--sw-py": true,
    "--sw-px": true,
    "--sw-radius-policy": true,
    "--sw-target-fine": true,
    "--sw-target-dense": true,
    "--sw-target-coarse": true,
  },
  pending: [
    ...[
      "art/art.css",
      "styles/content/figures.css",
      "styles/content/live-grid.css",
      "styles/docs-figures.css",
      "styles/feature-showcases.css",
      "styles/landing/architecture.css",
      "styles/landing/base.css",
      "styles/landing/code.css",
      "styles/landing/features.css",
      "styles/landing/hero.css",
      "styles/landing/responsive.css",
      "styles/landing/story-reel.css",
      "styles/react-workbench.css",
      "styles/showcase-capability-hero.css",
      "styles/showcase.css",
      "styles/showcases/demo-video.css",
      "styles/showcases/formatting.css",
      "styles/showcases/formula-assist.css",
      "styles/showcases/formulas.css",
      "styles/showcases/host-rows.css",
      "styles/showcases/hub-scenes.css",
      "styles/showcases/hub.css",
      "styles/showcases/interoperability.css",
      "styles/showcases/performance.css",
      "styles/showcases/proof-cards.css",
      "styles/showcases/proofs.css",
      "styles/site/figures.css",
      "styles/svelte-workbench.css",
      "styles/vanilla-workbench.css",
      "styles/vue-workbench.css",
      "styles/workbench-stage.css",
    ].map((file) => ({ file, owner: DOCS_ART })),
    ...[
      "styles/content/update.css",
      "styles/reset.css",
      "styles/site/api-reference.css",
      "styles/site/code-hovers.css",
      "styles/site/content-components.css",
      "styles/site/evidence.css",
      "styles/site/formula-reference.css",
      "styles/site/machine-compare.css",
      "styles/site/perf-bars.css",
      "styles/site/playground.css",
      "styles/site/release-change.css",
      "styles/site/speed-story.css",
      "styles/site/upgrade-guide.css",
      "styles/site/version-bars.css",
    ].map((file) => ({ file, owner: DOCS_PAGES })),
  ],
  stylesheets: () => css_files(join(ROOT, "docs/src")),
};

const ROOTS: readonly StyleRoot[] = [CORE_ROOT, DOCS_ROOT];

const NAMED_COLORS = new Set(
  (
    "aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue " +
    "blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk " +
    "crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki " +
    "darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen " +
    "darkslateblue darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue " +
    "dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite " +
    "gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki " +
    "lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan " +
    "lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen " +
    "lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime limegreen linen " +
    "magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen " +
    "mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream " +
    "mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid " +
    "palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum " +
    "powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown " +
    "seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen " +
    "steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen"
  ).split(" "),
);

const HEX_COLOR = /#[\da-f]{3,8}\b/giu;
const COLOR_FUNCTION = /(?<![-\w])(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(/giu;
const IDENTIFIER = /(?<![-\w])[a-z]+(?![-\w(])/giu;
const LENGTH = /(?<![-\w.])(-?\d*\.?\d+)(px|em|rem|ch|pt|pc|cm|mm|in|q)(?![-\w])/giu;
const DURATION = /(?<![-\w.])(\d*\.?\d+)(ms|s)(?![-\w])/giu;
const INTEGER = /^-?\d+$/u;
const DECLARATION = /([-\w]+)\s*:\s*([^;{}]+)(?=[;}])/gu;

export interface RawValue {
  readonly line: number;
  readonly property: string;
  readonly value: string;
  readonly reason: string;
}

/** Replaces every match of `pattern` with spaces, so offsets and lines stay put. */
function blank(text: string, pattern: RegExp): string {
  return text.replace(pattern, (match) => match.replace(/[^\n]/gu, " "));
}

function raw_reasons(property: string, value: string): string[] {
  const reasons: string[] = [];
  const bare = blank(value, /url\([^)]*\)|"[^"]*"|'[^']*'/gu);

  for (const match of bare.matchAll(HEX_COLOR)) reasons.push(`colour ${match[0]}`);
  for (const match of bare.matchAll(COLOR_FUNCTION)) reasons.push(`colour ${match[0]}…)`);
  for (const match of bare.matchAll(IDENTIFIER)) {
    if (NAMED_COLORS.has(match[0].toLowerCase())) reasons.push(`colour ${match[0]}`);
  }

  const without_colors = blank(bare, HEX_COLOR);
  for (const match of without_colors.matchAll(LENGTH)) {
    if (Number(match[1]) !== 0) reasons.push(`length ${match[0]}`);
  }
  for (const match of without_colors.matchAll(DURATION)) {
    if (Number(match[1]) !== 0) reasons.push(`duration ${match[0]}`);
  }
  const trimmed = value.trim();
  if (property === "z-index" && INTEGER.test(trimmed) && Number(trimmed) !== 0) {
    reasons.push(`z-index ${trimmed}`);
  }
  return reasons;
}

/** Every raw colour, length, duration and z-index in a stylesheet's declarations. */
export function findRawCssValues(
  css: string,
  inputs: Readonly<Record<string, true>> = CORE_ROOT.inputs,
): RawValue[] {
  const source = blank(css, /\/\*[\s\S]*?\*\//gu);
  const found: RawValue[] = [];

  for (const match of source.matchAll(DECLARATION)) {
    const [, property = "", value = ""] = match;
    if (inputs[property]) continue;

    const line = source.slice(0, match.index).split("\n").length;
    for (const reason of raw_reasons(property, value)) {
      found.push({ line, property, value: value.trim().replace(/\s+/gu, " "), reason });
    }
  }
  return found;
}

/**
 * The part of a stylesheet this check covers: none of the tokens file, none
 * of a file a migration still owns, and a pending file's text before its
 * marker.
 */
export function checkedPart(file: string, css: string, root: StyleRoot = CORE_ROOT): string {
  if (file === root.tokensFile) return "";

  const pending = root.pending.find((entry) => entry.file === file);
  if (pending === undefined) return css;
  if (pending.from === undefined) return "";

  const end = css.indexOf(pending.from);
  if (end < 0)
    throw new Error(`${file}: the pending marker ${pending.from} is gone; update the pending list`);
  return css.slice(0, end);
}

if (import.meta.main) {
  let failures = 0;
  for (const root of ROOTS) {
    for (const file of root.stylesheets()) {
      const css = readFileSync(join(root.dir, file), "utf8");
      for (const raw of findRawCssValues(checkedPart(file, css, root), root.inputs)) {
        failures++;
        const where = relative(ROOT, join(root.dir, file));
        console.error(`${where}:${raw.line}: ${raw.reason} in ${raw.property}: ${raw.value}`);
      }
    }
  }
  if (failures > 0) {
    console.error(
      `${failures} raw value(s). Read a token from the tokens file beside the sheet (see "Theming and CSS tokens" in the docs), or add one there.`,
    );
    process.exitCode = 1;
  }
}
