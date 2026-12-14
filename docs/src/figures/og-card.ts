/**
 * The social card's look: the page laid out on the site's sheet grid, as the
 * landing page is. A column is a tenth of the frame and a row is one height;
 * the page's words are a merged cell that covers the lines (its section with
 * the section's glyph, its title and its summary), and beside them a small
 * piece of the product shows what the page is about, in the grid's own
 * shapes: a formula bar, column and row headers, the selected cell, sheet
 * tabs, and a chart or data bars where the page's kind has one.
 *
 * - A guide: the landing's sales plan, with a revenue cell's formula selected.
 * - The landing page and a showcase: the plan's revenue, its total and its chart.
 * - An API entry point: its exports by kind, their total and data bars; a
 *   stylesheet or icon file: its package, file and kind.
 * - A function family: its first functions, with the first one's syntax under
 *   the formula bar as the grid's formula help shows it.
 * - A release post: its highlights, one row each.
 *
 * figures/og-images.ts decides which cards exist and renders them with resvg,
 * which draws no CSS: colours come resolved from styles/tokens.css, glyphs
 * from the core's icon sheet and the site's sprite, and text is measured
 * with the fonts' own advance widths so nothing overruns its cell.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { inflateSync } from "node:zlib";

import coreSheet from "@sheetwrite/core/icons.json" with { type: "json" };

import { entrySlug } from "../../../scripts/docs-paths.ts";
import {
  PLAN_CHART_TITLE,
  PLAN_HEADERS,
  PLAN_REGIONS,
  PLAN_TOTAL_LABEL,
  planCurrency,
  planTotals,
} from "../components/landing/plan-sheet.ts";
import publicApi from "../generated/public-api.json" with { type: "json" };
import { type SiteTheme, themeTokens, tokenColour } from "../lib/design-tokens.ts";
import { type GlyphName, glyphMarkup } from "../lib/glyphs.ts";
import { DOCS_NAVIGATION, type NavigationItem } from "../lib/navigation.ts";
import { LATEST_RELEASE, RELEASES, RELEASES_HREF, type Release } from "../lib/releases.ts";
import { HUB_INDEX } from "../showcases/capability-index.ts";

const DOCS = join(import.meta.dir, "../..");

/** What a card says: the page's address, title and summary, and the section it belongs to. */
export interface CardPage {
  readonly href: string;
  readonly title: string;
  readonly description: string;
  readonly section: string;
}

// ---- Fonts -------------------------------------------------------------------

/**
 * The site's three faces as static instances (resvg reads no variable
 * fonts), cut from the same sources as the site's files in docs/src/fonts,
 * under the same licences, Latin only: Recursive Sans 700 for headings,
 * Recursive Mono 400 for code and the column letters, Atkinson Hyperlegible
 * Next 400 and 700 for text.
 */
const FACES = {
  display: { file: "recursive-sans-700", family: "Recursive Sans", weight: 700 },
  mono: { file: "recursive-mono-400", family: "Recursive Mono", weight: 400 },
  text: {
    file: "atkinson-hyperlegible-next-400",
    family: "Atkinson Hyperlegible Next",
    weight: 400,
  },
  textBold: {
    file: "atkinson-hyperlegible-next-700",
    family: "Atkinson Hyperlegible Next",
    weight: 700,
  },
} as const;

type Face = keyof typeof FACES;

/** The TrueType font inside a WOFF 1.0 file: each table inflated and laid out again. */
function unpack_woff(woff: Buffer): Buffer {
  const count = woff.readUInt16BE(12);
  const directory = Buffer.alloc(12 + count * 16);
  directory.writeUInt32BE(woff.readUInt32BE(4), 0);
  directory.writeUInt16BE(count, 4);
  const log2 = Math.floor(Math.log2(count));
  directory.writeUInt16BE(2 ** log2 * 16, 6);
  directory.writeUInt16BE(log2, 8);
  directory.writeUInt16BE(count * 16 - 2 ** log2 * 16, 10);
  const tables: Buffer[] = [];
  let offset = directory.length;
  for (let index = 0; index < count; index += 1) {
    const entry = 44 + index * 20;
    const start = woff.readUInt32BE(entry + 4);
    const stored = woff.readUInt32BE(entry + 8);
    const length = woff.readUInt32BE(entry + 12);
    const data = woff.subarray(start, start + stored);
    const table = Buffer.alloc((length + 3) & ~3);
    (stored === length ? data : inflateSync(data)).copy(table);
    const record = 12 + index * 16;
    directory.writeUInt32BE(woff.readUInt32BE(entry), record);
    directory.writeUInt32BE(woff.readUInt32BE(entry + 16), record + 4);
    directory.writeUInt32BE(offset, record + 8);
    directory.writeUInt32BE(length, record + 12);
    tables.push(table);
    offset += table.length;
  }
  return Buffer.concat([directory, ...tables]);
}

/** Each character's advance width in ems, read from a TrueType font's cmap (format 4) and hmtx. */
function advance_widths(font: Buffer): ReadonlyMap<number, number> {
  const tables = new Map<string, number>();
  for (let index = 0; index < font.readUInt16BE(4); index += 1) {
    const record = 12 + index * 16;
    tables.set(font.toString("latin1", record, record + 4), font.readUInt32BE(record + 8));
  }
  const table = (tag: string) => {
    const offset = tables.get(tag);
    if (offset === undefined) throw new Error(`A card font has no ${tag} table`);
    return offset;
  };
  const em = font.readUInt16BE(table("head") + 18);
  const metric_count = font.readUInt16BE(table("hhea") + 34);
  const hmtx = table("hmtx");
  const cmap = table("cmap");
  let subtable: number | undefined;
  for (let index = 0; index < font.readUInt16BE(cmap + 2); index += 1) {
    const record = cmap + 4 + index * 8;
    const offset = cmap + font.readUInt32BE(record + 4);
    if (font.readUInt16BE(offset) === 4) subtable = offset;
  }
  if (subtable === undefined) throw new Error("A card font has no format 4 cmap");
  const segments = font.readUInt16BE(subtable + 6) / 2;
  const ends = subtable + 14;
  const starts = ends + segments * 2 + 2;
  const deltas = starts + segments * 2;
  const range_offsets = deltas + segments * 2;
  const widths = new Map<number, number>();
  for (let segment = 0; segment < segments; segment += 1) {
    const start = font.readUInt16BE(starts + segment * 2);
    const end = font.readUInt16BE(ends + segment * 2);
    const delta = font.readUInt16BE(deltas + segment * 2);
    const range_offset_at = range_offsets + segment * 2;
    const range_offset = font.readUInt16BE(range_offset_at);
    for (let code = start; code <= end && code !== 0xffff; code += 1) {
      let glyph = code;
      if (range_offset !== 0) {
        glyph = font.readUInt16BE(range_offset_at + range_offset + (code - start) * 2);
        if (glyph === 0) continue;
      }
      glyph = (glyph + delta) & 0xffff;
      widths.set(code, font.readUInt16BE(hmtx + Math.min(glyph, metric_count - 1) * 4) / em);
    }
  }
  return widths;
}

const FONT_DATA = Object.fromEntries(
  Object.entries(FACES).map(([face, { file }]) => [
    face,
    unpack_woff(readFileSync(join(DOCS, "src/fonts/cards", `${file}.woff`))),
  ]),
) as Record<Face, Buffer>;

/** The card fonts as TrueType files' contents, for resvg. */
export const CARD_FONTS: readonly Buffer[] = Object.values(FONT_DATA);
/** The family resvg falls back to. */
export const CARD_DEFAULT_FAMILY = FACES.text.family;

const ADVANCES = Object.fromEntries(
  Object.entries(FONT_DATA).map(([face, data]) => [face, advance_widths(data)]),
) as Record<Face, ReadonlyMap<number, number>>;

/** The width of `text` set in `face` at `size` pixels, kerning aside. */
function text_width(text: string, face: Face, size: number): number {
  const advances = ADVANCES[face];
  // A character the subset lacks draws as the font's missing glyph, about an "o" wide.
  const missing = advances.get(0x6f) ?? 0.5;
  let width = 0;
  for (const character of text) width += advances.get(character.codePointAt(0) ?? 0) ?? missing;
  return width * size;
}

/** `text` cut at a character boundary to fit `width`, as a cell clips its text at its edge. */
function fit(text: string, face: Face, size: number, width: number): string {
  if (text_width(text, face, size) <= width) return text;
  const characters = [...text];
  while (characters.length > 0 && text_width(characters.join(""), face, size) > width)
    characters.pop();
  return characters.join("").trimEnd();
}

/** Word wrap by measured width to `max_lines`; a cut last line ends in an ellipsis. */
function wrap(text: string, face: Face, size: number, width: number, max_lines: number) {
  // Long package paths break after their slashes as well as at spaces.
  const words = text.split(/\s+|(?<=\/)(?=[^\s/])/);
  const joins = text.match(/\s+|(?<=\/)(?=[^\s/])/g) ?? [];
  const lines: string[] = [];
  let line = "";
  for (const [index, word] of words.entries()) {
    const gap = index === 0 || /^\s/.test(joins[index - 1] ?? "") ? " " : "";
    const next = line === "" ? word : `${line}${gap}${word}`;
    if (text_width(next, face, size) <= width) {
      line = next;
      continue;
    }
    if (line !== "") lines.push(line);
    line = word;
    if (lines.length === max_lines) break;
  }
  if (lines.length < max_lines) {
    if (line !== "") lines.push(line);
    return lines;
  }
  const last = lines[max_lines - 1] ?? "";
  lines[max_lines - 1] = `${fit(last, face, size, width - text_width("…", face, size))}…`;
  return lines;
}

// ---- Colours -----------------------------------------------------------------

interface CardColours {
  readonly page: string;
  readonly header: string;
  readonly grid: string;
  readonly border: string;
  readonly fg: string;
  readonly strong: string;
  readonly muted: string;
  readonly accent: string;
  readonly accentStrong: string;
  readonly accentSoft: string;
}

const COLOURS: Readonly<Record<SiteTheme, CardColours>> = {
  light: theme_colours("light"),
  dark: theme_colours("dark"),
};

function theme_colours(theme: SiteTheme): CardColours {
  const tokens = themeTokens(theme);
  return {
    page: tokenColour(tokens, "--sw-surface-0"),
    header: tokenColour(tokens, "--sw-surface-1"),
    grid: tokenColour(tokens, "--sw-grid-line"),
    border: tokenColour(tokens, "--sw-border"),
    fg: tokenColour(tokens, "--sw-fg"),
    strong: tokenColour(tokens, "--sw-fg-strong"),
    muted: tokenColour(tokens, "--sw-fg-muted"),
    accent: tokenColour(tokens, "--sw-accent"),
    accentStrong: tokenColour(tokens, "--sw-accent-strong"),
    accentSoft: tokenColour(tokens, "--sw-accent-soft"),
  };
}

// ---- Layout ------------------------------------------------------------------

/** The card's layout in pixels and in the sheet's rows and columns. */
const L = {
  width: 1200,
  height: 630,
  /** The frame the columns divide; the rows run edge to edge, as on the landing page. */
  frameX: 60,
  column: 108,
  columns: 10,
  row: 35,
  /** A cell's text stands this far from the cell's left line. */
  pad: 16,
  /** The merged cell that holds the page's words: columns A to F, these rows. */
  words: { columns: 6, firstRow: 3, lastRow: 14 },
  brand: { row: 3, size: 24, mark: 22 },
  eyebrow: { row: 5, size: 18, tracking: 1.5, glyph: 24 },
  title: { row: 6, rowsPerLine: 2, size: 56, maxLines: 3 },
  description: { size: 23, maxLines: 3 },
  address: { row: 14, size: 18 },
  /** The product piece: columns G to J, from this row, this many rows tall. */
  piece: { column: 6, row: 5, rows: 10, rowHeader: 36 },
  cell: { size: 17, code: 15, header: 14 },
  /** The formula bar's boxes inside its row. */
  bar: { inset: 4, nameBox: 84, fx: 30, radius: 4 },
  selection: { stroke: 2, handle: 6 },
  /** The share of a column a data bar fills at most. */
  dataBar: 0.86,
} as const;

/** Space a capital letter takes above the baseline, in ems: text is centred on it in its row. */
const CAP_HEIGHT = 0.7;

const row_top = (row: number) => row * L.row;
const column_left = (column: number) => L.frameX + column * L.column;
/** The baseline that centres capitals of `size` in a box from `top`, `height` tall. */
const baseline = (top: number, height: number, size: number) =>
  Math.round(top + (height + CAP_HEIGHT * size) / 2);

const escape_xml = (text: string) =>
  text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

interface TextOptions {
  readonly x: number;
  readonly y: number;
  readonly face: Face;
  readonly size: number;
  readonly fill: string;
  readonly anchor?: "middle" | "end";
  readonly tracking?: number;
}

function text(content: string, options: TextOptions): string {
  const { family, weight } = FACES[options.face];
  const anchor = options.anchor === undefined ? "" : ` text-anchor="${options.anchor}"`;
  const tracking =
    options.tracking === undefined ? "" : ` letter-spacing="${String(options.tracking)}"`;
  return `<text x="${String(options.x)}" y="${String(options.y)}" font-family="${family}" font-weight="${String(weight)}" font-size="${String(options.size)}" fill="${options.fill}"${anchor}${tracking}>${escape_xml(content)}</text>`;
}

// ---- Glyphs ------------------------------------------------------------------

/** The core's icon sheet without its root element; its root's paint is set again per glyph. */
const CORE_SHEET =
  /<svg[^>]*>([\s\S]*)<\/svg>/.exec(
    readFileSync(Bun.resolveSync("@sheetwrite/core/icons.svg", DOCS), "utf8"),
  )?.[1] ?? "";
if (CORE_SHEET === "") throw new Error("@sheetwrite/core/icons.svg has no root element");

/** The site-only glyphs' drawings by symbol id, from the site's sprite. */
const SPRITE_GLYPHS = new Map(
  [
    ...readFileSync(join(DOCS, "src/icons/sprite.svg"), "utf8").matchAll(
      /<symbol id="(glyph-[a-z-]+)" viewBox="0 0 24 24">([\s\S]*?)<\/symbol>/g,
    ),
  ].map(([, id, body]) => [id ?? "", body ?? ""]),
);

/** The glyphs' shared grammar: a 24-unit cell, a 1.6 stroke with round caps and joins. */
const GLYPH_PAINT = `fill="none" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"`;

/** One product glyph, `size` pixels square at (`x`, `y`), placed the way lib/glyphs.ts places it on the site. */
function glyph(name: GlyphName, x: number, y: number, size: number, colour: string): string {
  const markup = glyphMarkup(name);
  const box = `x="${String(x)}" y="${String(y)}" width="${String(size)}" height="${String(size)}"`;
  if (markup.kind === "sprite") {
    const id = markup.href.slice(markup.href.indexOf("#") + 1);
    const drawing = SPRITE_GLYPHS.get(id);
    if (drawing === undefined) throw new Error(`The sprite has no ${id} symbol`);
    return `<svg ${box} viewBox="0 0 24 24" color="${colour}"><g ${GLYPH_PAINT} stroke="currentColor">${drawing}</g></svg>`;
  }
  // The sheet's offset in glyph sizes, as the site's CSS places the mask.
  const offset = /--sw-glyph-x:(-?[\d.]+);--sw-glyph-y:(-?[\d.]+)/.exec(markup.style);
  if (offset === null) throw new Error(`No sheet offset for the ${name} glyph`);
  const view_x = -Number(offset[1]) * coreSheet.cell;
  const view_y = -Number(offset[2]) * coreSheet.cell;
  return `<svg ${box} viewBox="${String(view_x)} ${String(view_y)} ${String(coreSheet.cell)} ${String(coreSheet.cell)}"><g ${GLYPH_PAINT} stroke="${colour}">${CORE_SHEET.replaceAll("#000", colour)}</g></svg>`;
}

/** Each sidebar address's glyph: its own, or the nearest one of the groups and section above it. */
function navigation_glyphs(): ReadonlyMap<string, GlyphName> {
  const glyphs = new Map<string, GlyphName>();
  const collect = (items: readonly NavigationItem[], inherited: GlyphName | undefined) => {
    for (const item of items) {
      const own = item.glyph ?? inherited;
      if (item.href !== undefined && own !== undefined) glyphs.set(item.href, own);
      collect(item.items ?? [], own);
    }
  };
  for (const section of DOCS_NAVIGATION) {
    if (section.href !== undefined && section.glyph !== undefined) {
      glyphs.set(section.href, section.glyph);
    }
    collect(section.items, section.glyph);
  }
  return glyphs;
}

const NAVIGATION_GLYPHS = navigation_glyphs();

/**
 * The glyph of `href` in the sidebar or, for a page the sidebar does not
 * list (an asset entry point), of the longest sidebar address it starts with.
 */
function navigation_glyph(href: string): GlyphName | undefined {
  let found = NAVIGATION_GLYPHS.get(href);
  let found_length = 0;
  if (found !== undefined) return found;
  for (const [address, name] of NAVIGATION_GLYPHS) {
    if (href.startsWith(address) && address.length > found_length) {
      found = name;
      found_length = address.length;
    }
  }
  return found;
}

const SHOWCASE_GLYPHS = new Map(
  HUB_INDEX.flatMap((group) => group.items).map((item) => [item.href, item.glyph]),
);

// ---- The product piece ---------------------------------------------------------

interface PieceCell {
  readonly text: string;
  readonly align?: "end";
  readonly strong?: boolean;
  readonly muted?: boolean;
  readonly code?: boolean;
  /** A data bar filling this share of the cell, in place of text. */
  readonly bar?: number;
}

interface PieceChart {
  readonly title: string;
  readonly labels: readonly string[];
  readonly values: readonly number[];
  /** The first column the chart covers; it runs to the piece's edge. */
  readonly column: number;
}

/** A small sheet: a formula bar, column letters, rows from 1, and its tab. */
interface SheetPiece {
  readonly nameBox: string;
  readonly formula: string;
  /** The formula help under the bar: a function's syntax with its first argument in bold. */
  readonly help?: { readonly name: string; readonly first: string; readonly rest: string };
  /** Column widths; the last one takes what the others leave. */
  readonly columns: readonly number[];
  readonly rows: readonly (readonly (PieceCell | undefined)[])[];
  /** The selected cell: a 1-based row and a 0-based column. */
  readonly selected: { readonly row: number; readonly column: number };
  readonly chart?: PieceChart;
  readonly tab: string;
}

/** The rows the piece's grid shows between its column letters and its tabs. */
const PIECE_SHEET_ROWS = L.piece.rows - 3;

const TOTALS = planTotals();

/** The landing's sales plan with West's revenue selected. */
const PLAN_PIECE: SheetPiece = {
  nameBox: "D3",
  formula: "=B3*C3",
  columns: [110, 88, 88],
  rows: [
    PLAN_HEADERS.map((header, index) => ({
      text: header,
      strong: true,
      ...(index > 0 ? { align: "end" as const } : {}),
    })),
    ...PLAN_REGIONS.map(([region, units, price], index) => [
      { text: region },
      { text: String(units), align: "end" as const },
      { text: planCurrency(price), align: "end" as const },
      { text: planCurrency(TOTALS.revenues[index] ?? 0), align: "end" as const },
    ]),
    [
      { text: PLAN_TOTAL_LABEL, strong: true },
      { text: String(TOTALS.units), align: "end", strong: true },
      undefined,
      { text: planCurrency(TOTALS.revenue), align: "end", strong: true },
    ],
  ],
  selected: { row: 3, column: 3 },
  tab: "Plan",
};

/** The plan's revenue and its total, with the chart the landing draws beside them. */
const CHART_PIECE: SheetPiece = {
  nameBox: "B6",
  formula: "=SUM(B2:B5)",
  columns: [96, 92, 102],
  rows: [
    [
      { text: PLAN_HEADERS[0], strong: true },
      { text: PLAN_HEADERS[3], strong: true, align: "end" },
    ],
    ...PLAN_REGIONS.map(([region], index) => [
      { text: region },
      { text: planCurrency(TOTALS.revenues[index] ?? 0), align: "end" as const },
    ]),
    [
      { text: PLAN_TOTAL_LABEL, strong: true },
      { text: planCurrency(TOTALS.revenue), align: "end", strong: true },
    ],
  ],
  selected: { row: 6, column: 1 },
  chart: {
    title: PLAN_CHART_TITLE,
    labels: PLAN_REGIONS.map(([region]) => region),
    values: TOTALS.revenues,
    column: 2,
  },
  tab: "Plan",
};

const EXPORT_KIND_LABELS: Readonly<Record<string, string>> = {
  interface: "Interfaces",
  type: "Types",
  function: "Functions",
  variable: "Variables",
  class: "Classes",
  enum: "Enums",
  namespace: "Namespaces",
};

const ASSET_KINDS: Readonly<Record<string, string>> = {
  ".css": "Stylesheet",
  ".svg": "SVG file",
  ".json": "JSON file",
};

/** An entry point's exports by kind with data bars, or an asset's package, file and kind. */
function api_piece(href: string): SheetPiece | undefined {
  for (const pkg of publicApi.packages) {
    for (const entry of pkg.entryPoints) {
      if (`/docs/api/${entrySlug(pkg.name, entry.subpath)}/` !== href) continue;
      if (entry.exports.length === 0) {
        const file = entry.subpath.replace(/^\.\//, "");
        const kind = ASSET_KINDS[/\.[a-z]+$/.exec(file)?.[0] ?? ""] ?? "File";
        return {
          nameBox: "B2",
          formula: file,
          columns: [96],
          rows: [
            [
              { text: "Package", strong: true },
              { text: pkg.name, code: true },
            ],
            [
              { text: "File", strong: true },
              { text: file, code: true },
            ],
            [{ text: "Kind", strong: true }, { text: kind }],
          ],
          selected: { row: 2, column: 1 },
          tab: "Entry",
        };
      }
      const counts = new Map<string, number>();
      for (const item of entry.exports) counts.set(item.kind, (counts.get(item.kind) ?? 0) + 1);
      // The header and the total take two of the rows.
      const kinds = [...counts]
        .sort((left, right) => right[1] - left[1])
        .slice(0, PIECE_SHEET_ROWS - 2);
      const largest = kinds[0]?.[1] ?? 1;
      const total_row = kinds.length + 2;
      return {
        nameBox: `B${String(total_row)}`,
        formula: `=SUM(B2:B${String(total_row - 1)})`,
        columns: [118, 84],
        rows: [
          [
            { text: "Kind", strong: true },
            { text: "Exports", strong: true, align: "end" },
          ],
          ...kinds.map(([kind, count]) => [
            { text: EXPORT_KIND_LABELS[kind] ?? kind },
            { text: String(count), align: "end" as const },
            { text: "", bar: count / largest },
          ]),
          [
            { text: "Total", strong: true },
            { text: String(entry.exports.length), align: "end", strong: true },
          ],
        ],
        selected: { row: total_row, column: 1 },
        tab: "Exports",
      };
    }
  }
  return undefined;
}

interface FamilyFunction {
  readonly name: string;
  readonly args: readonly string[];
  readonly summary: string;
}

/** A function family's functions in its table's order (generated/formula-tables). */
function family_functions(slug: string): FamilyFunction[] {
  const html = readFileSync(join(DOCS, "src/generated/formula-tables", `${slug}.html`), "utf8");
  const functions: FamilyFunction[] = [];
  for (const [, name, syntax, summary] of html.matchAll(
    /data-formula-name="([^"]+)"[^>]*><td><code[^>]*>([\s\S]*?)<\/code><\/td><td[^>]*>([\s\S]*?)<\/td>/g,
  )) {
    if (name === undefined || syntax === undefined || summary === undefined) continue;
    const args = [...syntax.matchAll(/<span class="sw-formula-arg"[^>]*>([\s\S]*?)<\/span>/g)].map(
      ([, arg]) => (arg ?? "").replace(/<[^>]+>/g, ""),
    );
    functions.push({ name, args, summary: summary.replace(/<[^>]+>/g, "") });
  }
  return functions;
}

/** A family's first functions, with a formula being typed in the next row and its help under the bar. */
function family_piece(href: string): SheetPiece | undefined {
  const slug = /^\/docs\/reference\/formula-functions\/([^/]+)\/$/.exec(href)?.[1];
  if (slug === undefined) return undefined;
  const functions = family_functions(slug);
  const [first] = functions;
  if (first === undefined) return undefined;
  // The header, then the listed functions, a count of the rest, and the row being typed in.
  const listed = functions.slice(0, PIECE_SHEET_ROWS - 3);
  const more = functions.length - listed.length;
  const typing_row = listed.length + (more > 0 ? 3 : 2);
  return {
    nameBox: first.name,
    formula: `=${first.name}(`,
    help: { name: first.name, first: first.args[0] ?? "", rest: first.args.slice(1).join(", ") },
    columns: [118],
    rows: [
      [
        { text: "Function", strong: true },
        { text: "What it does", strong: true },
      ],
      ...listed.map((item) => [{ text: item.name, code: true }, { text: item.summary }]),
      ...(more > 0 ? [[undefined, { text: `and ${String(more)} more`, muted: true }]] : []),
      [{ text: `=${first.name}(`, code: true }],
    ],
    selected: { row: typing_row, column: 0 },
    tab: "Functions",
  };
}

const RELEASE_BY_HREF = new Map<string, Release>([
  [RELEASES_HREF, LATEST_RELEASE],
  ...RELEASES.map((release) => [`${RELEASES_HREF}${release.version}/`, release] as const),
]);

/** A release's highlights: what each one covers and what changed. */
function release_piece(href: string): SheetPiece | undefined {
  const release = RELEASE_BY_HREF.get(href);
  if (release === undefined) return undefined;
  const tiles = release.figure.tiles.slice(0, PIECE_SHEET_ROWS - 1);
  const [first] = tiles;
  if (first === undefined) return undefined;
  return {
    nameBox: "B2",
    formula: first[2].join(" "),
    columns: [112],
    rows: [
      [
        { text: "Area", strong: true },
        { text: "What changed", strong: true },
      ],
      ...tiles.map((tile) => [{ text: tile[1] }, { text: tile[2].join(" ") }]),
    ],
    selected: { row: 2, column: 1 },
    tab: release.version,
  };
}

/** What a page's card shows beside its words, by the page's kind. */
function piece_for(href: string): SheetPiece {
  if (href === "/" || !href.startsWith("/docs/")) return CHART_PIECE;
  return api_piece(href) ?? family_piece(href) ?? release_piece(href) ?? PLAN_PIECE;
}

/** The product piece: a small sheet whose rows are the card's own rows. */
function sheet_piece(piece: SheetPiece, colours: CardColours): string {
  const left = column_left(L.piece.column);
  const right = column_left(L.columns);
  const top = row_top(L.piece.row);
  const bottom = row_top(L.piece.row + L.piece.rows);
  const grid_left = left + L.piece.rowHeader;
  const grid_top = top + 2 * L.row;
  const tabs_top = bottom - L.row;
  const lefts = [grid_left];
  for (const width of piece.columns) lefts.push((lefts.at(-1) ?? grid_left) + width);
  const column_edges = [...lefts, right];
  const parts: string[] = [
    `<rect x="${String(left)}" y="${String(top)}" width="${String(right - left)}" height="${String(bottom - top)}" fill="${colours.page}"/>`,
    // The headers' band: the column letters and the row numbers.
    `<rect x="${String(left)}" y="${String(top + L.row)}" width="${String(right - left)}" height="${String(L.row)}" fill="${colours.header}"/>`,
    `<rect x="${String(left)}" y="${String(grid_top)}" width="${String(L.piece.rowHeader)}" height="${String(tabs_top - grid_top)}" fill="${colours.header}"/>`,
    `<rect x="${String(left)}" y="${String(tabs_top)}" width="${String(right - left)}" height="${String(L.row)}" fill="${colours.header}"/>`,
  ];
  const lines: string[] = [];
  for (let row = 0; row <= PIECE_SHEET_ROWS; row += 1) {
    const y = grid_top + row * L.row + 0.5;
    lines.push(`M${String(left)} ${String(y)}H${String(right)}`);
  }
  lines.push(`M${String(left)} ${String(top + L.row + 0.5)}H${String(right)}`);
  for (const x of column_edges.slice(0, -1)) {
    lines.push(`M${String(x + 0.5)} ${String(top + L.row)}V${String(tabs_top)}`);
  }
  parts.push(`<path d="${lines.join("")}" stroke="${colours.border}" fill="none"/>`);
  for (const [index, x] of lefts.entries()) {
    const width = (column_edges[index + 1] ?? right) - x;
    parts.push(
      text(String.fromCharCode(0x41 + index), {
        x: x + width / 2,
        y: baseline(top + L.row, L.row, L.cell.header),
        face: "mono",
        size: L.cell.header,
        fill: colours.muted,
        anchor: "middle",
      }),
    );
  }
  for (let row = 1; row <= PIECE_SHEET_ROWS; row += 1) {
    parts.push(
      text(String(row), {
        x: left + L.piece.rowHeader / 2,
        y: baseline(grid_top + (row - 1) * L.row, L.row, L.cell.header),
        face: "mono",
        size: L.cell.header,
        fill: colours.muted,
        anchor: "middle",
      }),
    );
  }
  parts.push(formula_bar(piece, colours, { left, right, top }));
  parts.push(...cells(piece, colours, { column_edges, grid_top, right }));
  if (piece.chart !== undefined) {
    parts.push(chart(piece.chart, colours, { column_edges, grid_top, tabs_top, right }));
  }
  parts.push(tabs(piece.tab, colours, { left, right, tabs_top }));
  if (piece.help !== undefined) parts.push(formula_help(piece.help, colours, { left, right, top }));
  parts.push(
    `<rect x="${String(left + 0.5)}" y="${String(top + 0.5)}" width="${String(right - left - 1)}" height="${String(bottom - top - 1)}" fill="none" stroke="${colours.border}"/>`,
  );
  return parts.join("\n");
}

interface PieceBox {
  readonly left: number;
  readonly right: number;
  readonly top: number;
}

const FORMULA_FIELD_LEFT = L.bar.inset + L.bar.nameBox + L.bar.fx;

function formula_bar(piece: SheetPiece, colours: CardColours, { left, right, top }: PieceBox) {
  const box_top = top + L.bar.inset;
  const box_height = L.row - 2 * L.bar.inset;
  const name_left = left + L.bar.inset;
  const field_left = left + FORMULA_FIELD_LEFT;
  const field_width = right - L.bar.inset - field_left;
  const middle = baseline(top, L.row, L.cell.code);
  return [
    `<rect x="${String(name_left + 0.5)}" y="${String(box_top + 0.5)}" width="${String(L.bar.nameBox - 1)}" height="${String(box_height - 1)}" rx="${String(L.bar.radius)}" fill="${colours.header}" stroke="${colours.border}"/>`,
    text(fit(piece.nameBox, "mono", L.cell.code, L.bar.nameBox - L.pad), {
      x: name_left + L.bar.nameBox / 2,
      y: middle,
      face: "mono",
      size: L.cell.code,
      fill: colours.fg,
      anchor: "middle",
    }),
    text("fx", {
      x: name_left + L.bar.nameBox + L.bar.fx / 2,
      y: middle,
      face: "mono",
      size: L.cell.code,
      fill: colours.muted,
      anchor: "middle",
    }),
    `<rect x="${String(field_left + 0.5)}" y="${String(box_top + 0.5)}" width="${String(field_width - 1)}" height="${String(box_height - 1)}" rx="${String(L.bar.radius)}" fill="${colours.header}" stroke="${colours.border}"/>`,
    text(fit(piece.formula, "mono", L.cell.code, field_width - L.pad), {
      x: field_left + L.pad / 2,
      y: middle,
      face: "mono",
      size: L.cell.code,
      fill: colours.strong,
    }),
  ].join("\n");
}

interface CellGrid {
  readonly column_edges: readonly number[];
  readonly grid_top: number;
  readonly right: number;
}

function cells(piece: SheetPiece, colours: CardColours, grid: CellGrid): string[] {
  const { column_edges, grid_top, right } = grid;
  const parts: string[] = [];
  const inset = L.pad / 2;
  for (const [row_index, row] of piece.rows.entries()) {
    const top = grid_top + row_index * L.row;
    for (const [column, cell] of row.entries()) {
      if (cell === undefined) continue;
      const x = column_edges[column] ?? right;
      // Text runs on over empty cells to its right, as a sheet's does, and stops at the next filled one.
      let end = column + 1;
      while (end < column_edges.length - 1 && row[end] === undefined) end += 1;
      const width = (column_edges[end] ?? right) - x;
      if (cell.bar !== undefined) {
        const bar_width = Math.max(2, Math.round((width - 2 * inset) * L.dataBar * cell.bar));
        parts.push(
          `<rect x="${String(x + inset)}" y="${String(top + inset)}" width="${String(bar_width)}" height="${String(L.row - 2 * inset)}" rx="2" fill="${colours.accent}"/>`,
        );
        continue;
      }
      const face: Face = cell.code === true ? "mono" : cell.strong === true ? "textBold" : "text";
      const size = cell.code === true ? L.cell.code : L.cell.size;
      const content = fit(cell.text, face, size, width - 2 * inset);
      const is_end = cell.align === "end";
      parts.push(
        text(content, {
          x: is_end ? (column_edges[column + 1] ?? right) - inset : x + inset,
          y: baseline(top, L.row, size),
          face,
          size,
          fill: cell.muted === true ? colours.muted : colours.strong,
          ...(is_end ? { anchor: "end" as const } : {}),
        }),
      );
    }
  }
  const { row, column } = piece.selected;
  const x = column_edges[column] ?? right;
  const width = (column_edges[column + 1] ?? right) - x;
  const y = grid_top + (row - 1) * L.row;
  const half = L.selection.stroke / 2;
  const handle = L.selection.handle;
  parts.unshift(
    `<rect x="${String(x)}" y="${String(y)}" width="${String(width)}" height="${String(L.row)}" fill="${colours.accentSoft}"/>`,
  );
  parts.push(
    `<rect x="${String(x + half)}" y="${String(y + half)}" width="${String(width - L.selection.stroke)}" height="${String(L.row - L.selection.stroke)}" fill="none" stroke="${colours.accent}" stroke-width="${String(L.selection.stroke)}"/>`,
    `<rect x="${String(x + width - handle / 2 - half)}" y="${String(y + L.row - handle / 2 - half)}" width="${String(handle)}" height="${String(handle)}" fill="${colours.accent}" stroke="${colours.page}"/>`,
  );
  return parts;
}

interface ChartBox extends CellGrid {
  readonly tabs_top: number;
}

/** Chart layout inside its frame, in pixels. */
const CHART = {
  inset: 6,
  titleSize: 15,
  labelSize: 13,
  barShare: 0.46,
  plotTop: 34,
  plotBottom: 24,
};

function chart(spec: PieceChart, colours: CardColours, box: ChartBox): string {
  const x = (box.column_edges[spec.column] ?? box.right) + CHART.inset;
  const y = box.grid_top + CHART.inset;
  const width = box.right - CHART.inset - x;
  const height = box.tabs_top - CHART.inset - y;
  const plot_top = y + CHART.plotTop;
  const plot_bottom = y + height - CHART.plotBottom;
  const largest = Math.max(...spec.values);
  const slot = (width - 2 * CHART.inset) / spec.values.length;
  const bar_width = Math.round(slot * CHART.barShare);
  const parts = [
    `<rect x="${String(x + 0.5)}" y="${String(y + 0.5)}" width="${String(width - 1)}" height="${String(height - 1)}" fill="${colours.header}" stroke="${colours.border}"/>`,
    text(fit(spec.title, "text", CHART.titleSize, width - L.pad), {
      x: x + width / 2,
      y: y + CHART.inset + CHART.titleSize,
      face: "text",
      size: CHART.titleSize,
      fill: colours.fg,
      anchor: "middle",
    }),
    `<path d="M${String(x + CHART.inset)} ${String(plot_bottom + 0.5)}H${String(x + width - CHART.inset)}" stroke="${colours.border}"/>`,
  ];
  for (const [index, value] of spec.values.entries()) {
    const centre = x + CHART.inset + slot * (index + 0.5);
    const bar_height = Math.round(((plot_bottom - plot_top) * value) / largest);
    parts.push(
      `<rect x="${String(Math.round(centre - bar_width / 2))}" y="${String(plot_bottom - bar_height)}" width="${String(bar_width)}" height="${String(bar_height)}" fill="${colours.accent}"/>`,
      text(spec.labels[index] ?? "", {
        x: centre,
        y: plot_bottom + CHART.labelSize + CHART.inset,
        face: "text",
        size: CHART.labelSize,
        fill: colours.muted,
        anchor: "middle",
      }),
    );
  }
  return parts.join("\n");
}

function tabs(
  name: string,
  colours: CardColours,
  { left, right, tabs_top }: { left: number; right: number; tabs_top: number },
) {
  const tab_left = left + L.bar.inset;
  const tab_width = text_width(name, "textBold", L.cell.size) + 2 * L.pad;
  const middle = baseline(tabs_top, L.row, L.cell.size);
  return [
    `<rect x="${String(tab_left)}" y="${String(tabs_top + L.bar.inset)}" width="${String(Math.round(tab_width))}" height="${String(L.row - 2 * L.bar.inset)}" rx="${String(L.bar.radius)}" fill="${colours.accentSoft}"/>`,
    text(name, {
      x: tab_left + L.pad,
      y: middle,
      face: "textBold",
      size: L.cell.size,
      fill: colours.accentStrong,
    }),
    text("Ready", {
      x: right - L.pad,
      y: middle,
      face: "text",
      size: L.cell.size,
      fill: colours.muted,
      anchor: "end",
    }),
  ].join("\n");
}

/** A function's syntax under the formula bar, its first argument in bold, as the grid's formula help sets it. */
function formula_help(
  help: NonNullable<SheetPiece["help"]>,
  colours: CardColours,
  { left, right, top }: PieceBox,
) {
  const x = left + FORMULA_FIELD_LEFT;
  const y = top + L.row - L.bar.inset / 2;
  const size = L.cell.code;
  const opening = `${help.name}(`;
  const rest = help.rest === "" ? ")" : `, ${help.rest})`;
  const available = right - L.bar.inset - x - L.pad;
  const first_width = text_width(help.first, "textBold", size);
  const rest_text = fit(
    rest,
    "mono",
    size,
    available - text_width(opening, "mono", size) - first_width,
  );
  const width = Math.min(
    right - L.bar.inset - x,
    text_width(opening + rest_text, "mono", size) + first_width + L.pad,
  );
  const middle = baseline(y, L.row - L.bar.inset, size);
  const opening_end = x + L.pad / 2 + text_width(opening, "mono", size);
  return [
    `<rect x="${String(x + 0.5)}" y="${String(y + 0.5)}" width="${String(Math.round(width) - 1)}" height="${String(L.row - L.bar.inset - 1)}" rx="${String(L.bar.radius)}" fill="${colours.page}" stroke="${colours.border}"/>`,
    text(opening, { x: x + L.pad / 2, y: middle, face: "mono", size, fill: colours.fg }),
    text(help.first, { x: opening_end, y: middle, face: "textBold", size, fill: colours.strong }),
    text(rest_text, {
      x: opening_end + first_width,
      y: middle,
      face: "mono",
      size,
      fill: colours.fg,
    }),
  ].join("\n");
}

// ---- The card ----------------------------------------------------------------

/** The sheet the card is laid out on: its column letters, and its lines. */
function sheet_background(colours: CardColours): string {
  const lines: string[] = [];
  for (let row = 1; row * L.row < L.height; row += 1) {
    lines.push(`M0 ${String(row_top(row) + 0.5)}H${String(L.width)}`);
  }
  for (let column = 0; column <= L.columns; column += 1) {
    lines.push(`M${String(column_left(column) + 0.5)} 0V${String(L.height)}`);
  }
  const letters = Array.from({ length: L.columns }, (_, column) =>
    text(String.fromCharCode(0x41 + column), {
      x: column_left(column) + L.column / 2,
      y: baseline(0, L.row, L.cell.header),
      face: "mono",
      size: L.cell.header,
      fill: colours.muted,
      anchor: "middle",
    }),
  );
  return [
    `<rect width="${String(L.width)}" height="${String(L.height)}" fill="${colours.page}"/>`,
    `<rect width="${String(L.width)}" height="${String(L.row)}" fill="${colours.header}"/>`,
    `<path d="${lines.join("")}" stroke="${colours.grid}" fill="none"/>`,
    `<path d="M0 ${String(L.row + 0.5)}H${String(L.width)}" stroke="${colours.border}"/>`,
    ...letters,
  ].join("\n");
}

/** The logo's mark: a sheet of four cells. */
function brand_mark(x: number, y: number, size: number, colour: string) {
  const scale = size / 32;
  return `<g transform="translate(${String(x)} ${String(y)}) scale(${String(scale)})" fill="none" stroke="${colour}" stroke-width="2.5" stroke-linejoin="round"><rect x="3" y="3" width="26" height="26" rx="5"/><path d="M3 11h26M11 3v26M20 11v18M11 20h18"/></g>`;
}

function card_glyph(href: string): GlyphName | undefined {
  if (href === "/") return undefined;
  return SHOWCASE_GLYPHS.get(href) ?? navigation_glyph(href) ?? "site:features";
}

/** The card of `page` in `theme`, as an SVG document for resvg. */
export function cardSvg(page: CardPage, theme: SiteTheme): string {
  const colours = COLOURS[theme];
  const words_left = column_left(0);
  const words_right = column_left(L.words.columns);
  const x = words_left + L.pad;
  const text_width_max = words_right - x - L.pad;
  const title_lines = wrap(page.title, "display", L.title.size, text_width_max, L.title.maxLines);
  const title_bottom_row = L.title.row + title_lines.length * L.title.rowsPerLine;
  const description_lines = wrap(
    page.description,
    "text",
    L.description.size,
    text_width_max,
    Math.min(L.description.maxLines, L.address.row - 1 - title_bottom_row),
  );
  const brand_top = row_top(L.brand.row);
  const eyebrow_top = row_top(L.eyebrow.row);
  const section_glyph = card_glyph(page.href);
  const eyebrow_x = section_glyph === undefined ? x : x + L.eyebrow.glyph + L.pad / 2;
  const parts = [
    sheet_background(colours),
    // The page's words: one merged cell that covers the lines under it.
    `<rect x="${String(words_left + 1)}" y="${String(row_top(L.words.firstRow) + 1)}" width="${String(words_right - words_left - 1)}" height="${String(row_top(L.words.lastRow + 1) - row_top(L.words.firstRow) - 1)}" fill="${colours.page}"/>`,
    brand_mark(x, brand_top + (L.row - L.brand.mark) / 2, L.brand.mark, colours.accent),
    text("Sheetwrite", {
      x: x + L.brand.mark + L.pad / 2,
      y: baseline(brand_top, L.row, L.brand.size),
      face: "display",
      size: L.brand.size,
      fill: colours.strong,
    }),
    section_glyph === undefined
      ? ""
      : glyph(
          section_glyph,
          x,
          eyebrow_top + (L.row - L.eyebrow.glyph) / 2,
          L.eyebrow.glyph,
          colours.accentStrong,
        ),
    text(page.section.toUpperCase(), {
      x: eyebrow_x,
      y: baseline(eyebrow_top, L.row, L.eyebrow.size),
      face: "mono",
      size: L.eyebrow.size,
      fill: colours.accentStrong,
      tracking: L.eyebrow.tracking,
    }),
    ...title_lines.map((line, index) =>
      text(line, {
        x,
        y: baseline(
          row_top(L.title.row + index * L.title.rowsPerLine),
          L.title.rowsPerLine * L.row,
          L.title.size,
        ),
        face: "display",
        size: L.title.size,
        fill: colours.strong,
      }),
    ),
    ...description_lines.map((line, index) =>
      text(line, {
        x,
        y: baseline(row_top(title_bottom_row + index), L.row, L.description.size),
        face: "text",
        size: L.description.size,
        fill: colours.muted,
      }),
    ),
    text(wrap(`sheetwrite.dev${page.href}`, "mono", L.address.size, text_width_max, 1)[0] ?? "", {
      x,
      y: baseline(row_top(L.address.row), L.row, L.address.size),
      face: "mono",
      size: L.address.size,
      fill: colours.muted,
    }),
    sheet_piece(piece_for(page.href), colours),
  ];
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${String(L.width)}" height="${String(L.height)}" viewBox="0 0 ${String(L.width)} ${String(L.height)}">\n${parts.join("\n")}\n</svg>`;
}
