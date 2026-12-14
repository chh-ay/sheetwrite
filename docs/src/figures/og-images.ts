/**
 * Renders the social cards after `vite build`: one 1200×630 PNG per indexed
 * page that has its own card, at the path `ogImagePath` gives the page's
 * `og:image`, the landing page's included. A page in a shared-card section
 * shows its group's card (`cardHref`), so it gets none here. Each card shows
 * the page's section, title and description; its look is figures/og-card.ts.
 *
 *   bun src/figures/og-images.ts dist/client     (after the vite build; the
 *   argument is the built client directory of either docs app)
 */
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { mkdir, writeFile } from "node:fs/promises";
import { availableParallelism, tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { crc32, deflateSync } from "node:zlib";

import { renderAsync } from "@resvg/resvg-js";

import type { SiteTheme } from "../lib/design-tokens.ts";
import { DOCS_NAVIGATION, type NavigationItem } from "../lib/navigation.ts";
import { RELEASES, releaseHref } from "../lib/releases.ts";
import { cardHref, ogImagePath } from "../lib/seo.ts";
import { CARD_DEFAULT_FAMILY, CARD_FONTS, type CardPage, cardSvg } from "./og-card.ts";

const [client_directory] = process.argv.slice(2);
if (client_directory === undefined) {
  throw new Error("usage: bun og-images.ts <built client directory>");
}
const CLIENT = resolve(client_directory);
/** Social platforms fetch cards on demand; each stays small. */
const MAX_CARD_BYTES = 60 * 1024;
/**
 * A page has one card for every reader, whatever their theme: the dark one,
 * the brand's mint on navy.
 */
const CARD_THEME: SiteTheme = "dark";

/** Section labels of the paths the sidebar does not list page by page. */
const PATH_SECTIONS: Readonly<Record<string, string>> = {
  start: "Getting started",
  frameworks: "Frameworks",
  concepts: "Concepts",
  features: "Features",
  "import-export": "Import and export",
  tutorials: "Tutorials",
  api: "API reference",
  reference: "Reference",
  performance: "Performance",
  releases: "Releases",
  showcases: "Showcases",
  react: "Frameworks",
  vue: "Frameworks",
  svelte: "Frameworks",
  vanilla: "Frameworks",
};

/** The key of a page's section: the segment after `/docs/`, or the first one outside the docs. */
const section_key = (href: string) => href.split("/")[href.startsWith("/docs/") ? 2 : 1] ?? "";

const decode_entities = (text: string) =>
  text
    .replace(/&#x([0-9a-f]+);/gi, (_, hex: string) =>
      String.fromCodePoint(Number.parseInt(hex, 16)),
    )
    .replace(/&#(\d+);/g, (_, code: string) => String.fromCodePoint(Number(code)))
    .replaceAll("&quot;", '"')
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&");

/** The posts of releases that are not published yet. */
const NEXT_RELEASE_HREFS = new Set(
  RELEASES.filter((release) => release.unreleased === true).map((release) =>
    releaseHref(release.version),
  ),
);

/** The sidebar section that lists `href`, or the section its path names; an unpublished release post is the next release. */
function section_of(href: string): string {
  if (NEXT_RELEASE_HREFS.has(href)) return "Next release";
  const lists = (items: readonly NavigationItem[]): boolean =>
    items.some((item) => item.href === href || lists(item.items ?? []));
  const section = DOCS_NAVIGATION.find((entry) => entry.href === href || lists(entry.items));
  return section?.label ?? PATH_SECTIONS[section_key(href)] ?? "Documentation";
}

/** Text of the first element whose opening tag matches `tag`, tags stripped. */
const element_text = (html: string, tag: string) =>
  new RegExp(`<${tag}[^>]*>([\\s\\S]*?)<\\/${tag.split(/\b/)[0] ?? tag}>`)
    .exec(html)?.[1]
    ?.replace(/<[^>]+>/g, "");

/** A prerendered page's card, or none when it is not indexed or shows its group's card. */
function card_page(path: string, href: string): CardPage | undefined {
  const html = readFileSync(path, "utf8");
  // Either app's head: a meta tag may carry other attributes first.
  if (/<meta\b[^>]*\bname="robots"[^>]*\bcontent="noindex/.test(html)) return undefined;
  const description = new RegExp(
    `<meta\\b[^>]*\\bproperty="og:description"[^>]*\\bcontent="([^"]*)"`,
  ).exec(html)?.[1];
  const title = element_text(html, "h1");
  if (title === undefined || description === undefined || cardHref(href) !== href) {
    return undefined;
  }
  // The landing page's section is its own eyebrow.
  const section = href === "/" ? element_text(html, 'p class="sw-lp-eyebrow"') : section_of(href);
  if (section === undefined) throw new Error("The landing page has no eyebrow for its card");
  return {
    href,
    title: decode_entities(title).trim(),
    description: decode_entities(description),
    section: decode_entities(section).trim(),
  };
}

/** Every prerendered page that search engines index and that has its own card. */
function card_pages(): CardPage[] {
  const pages: CardPage[] = [];
  const walk = (directory: string) => {
    for (const entry of readdirSync(directory)) {
      const path = join(directory, entry);
      if (statSync(path).isDirectory()) walk(path);
      else if (entry === "index.html") {
        const at = relative(CLIENT, directory).split("\\").join("/");
        const page = card_page(path, at === "" ? "/" : `/${at}/`);
        if (page !== undefined) pages.push(page);
      }
    }
  };
  walk(CLIENT);
  return pages;
}

/** A PNG palette holds at most this many colours. */
const PALETTE_SIZE = 256;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const PNG_BIT_DEPTH = 8;
const PNG_INDEXED_COLOUR = 3;

function png_chunk(type: string, data: Buffer): Buffer {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
  const check = Buffer.alloc(4);
  check.writeUInt32BE(crc32(body) >>> 0);
  return Buffer.concat([length, body, check]);
}

/** The 24-bit RGB colour of the RGBA pixel at `offset`; a card is opaque, so alpha is left out. */
const pixel_colour = (rgba: Uint8Array, offset: number) =>
  ((rgba[offset] ?? 0) << 16) | ((rgba[offset + 1] ?? 0) << 8) | (rgba[offset + 2] ?? 0);

/**
 * A card as an indexed-colour PNG, about half the size of resvg's RGBA one.
 * A card is flat colours and their anti-aliased edges, about 260 to 310
 * colours in all: the 256 most used make the palette, and each rarer one
 * (a few dozen pixels of a text edge) takes its nearest palette colour.
 */
function palette_png(rgba: Uint8Array, width: number, height: number): Buffer {
  const counts = new Map<number, number>();
  for (let offset = 0; offset < rgba.length; offset += 4) {
    const colour = pixel_colour(rgba, offset);
    counts.set(colour, (counts.get(colour) ?? 0) + 1);
  }
  const palette = [...counts]
    .sort((left, right) => right[1] - left[1])
    .slice(0, PALETTE_SIZE)
    .map(([colour]) => colour);
  const indexes = new Map(palette.map((colour, index) => [colour, index]));
  for (const colour of counts.keys()) {
    if (indexes.has(colour)) continue;
    let nearest = 0;
    let nearest_distance = Number.POSITIVE_INFINITY;
    for (const [index, candidate] of palette.entries()) {
      const red = (candidate >> 16) - (colour >> 16);
      const green = ((candidate >> 8) & 0xff) - ((colour >> 8) & 0xff);
      const blue = (candidate & 0xff) - (colour & 0xff);
      const distance = red * red + green * green + blue * blue;
      if (distance < nearest_distance) {
        nearest = index;
        nearest_distance = distance;
      }
    }
    indexes.set(colour, nearest);
  }
  // Each scanline starts with its filter type, 0: indexes compress well unfiltered.
  const scanlines = Buffer.alloc((width + 1) * height);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const offset = (y * width + x) * 4;
      scanlines[y * (width + 1) + 1 + x] = indexes.get(pixel_colour(rgba, offset)) ?? 0;
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = PNG_BIT_DEPTH;
  header[9] = PNG_INDEXED_COLOUR;
  const colours = Buffer.alloc(palette.length * 3);
  for (const [index, colour] of palette.entries()) {
    colours[index * 3] = colour >> 16;
    colours[index * 3 + 1] = (colour >> 8) & 0xff;
    colours[index * 3 + 2] = colour & 0xff;
  }
  return Buffer.concat([
    PNG_SIGNATURE,
    png_chunk("IHDR", header),
    png_chunk("PLTE", colours),
    png_chunk("IDAT", deflateSync(scanlines, { level: 9, memLevel: 9 })),
    png_chunk("IEND", Buffer.alloc(0)),
  ]);
}

const started = performance.now();
// resvg loads fonts from files: write each one once into a scratch folder.
const scratch = mkdtempSync(join(tmpdir(), "sheetwrite-og-"));
const font_files = CARD_FONTS.map((font, index) => {
  const file = join(scratch, `${String(index)}.ttf`);
  writeFileSync(file, font);
  return file;
});
const pages = card_pages();
const queue = [...pages];
let largest = 0;
let total = 0;
const worker = async () => {
  for (let page = queue.pop(); page !== undefined; page = queue.pop()) {
    const image = await renderAsync(cardSvg(page, CARD_THEME), {
      font: {
        fontFiles: font_files,
        loadSystemFonts: false,
        defaultFontFamily: CARD_DEFAULT_FAMILY,
      },
    });
    const png = palette_png(image.pixels, image.width, image.height);
    if (png.length > MAX_CARD_BYTES) {
      throw new Error(`The card of ${page.href} is ${String(png.length)} B`);
    }
    largest = Math.max(largest, png.length);
    total += png.length;
    const out = join(CLIENT, ogImagePath(page.href));
    await mkdir(dirname(out), { recursive: true });
    await writeFile(out, png);
  }
};
try {
  await Promise.all(Array.from({ length: availableParallelism() }, worker));
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
console.log(
  `Rendered ${String(pages.length)} social cards in ${((performance.now() - started) / 1000).toFixed(1)} s; ${(total / 1024 / 1024).toFixed(1)} MiB in all, largest ${(largest / 1024).toFixed(1)} KiB`,
);
