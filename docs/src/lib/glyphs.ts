import coreSheet from "@sheetwrite/core/icons.json" with { type: "json" };

import { iconHref } from "../icons/icon-href.js";
import { ICON_NAMES, type IconName } from "../icons/icon-names.js";

/*
 * The product's glyphs on the site: the command glyphs of the ribbon and the
 * toolbar, from the core's own icon sheet (`@sheetwrite/core/icons.svg`, drawn
 * as a mask cropped to one cell, the way the ribbon draws it), and the few
 * site-only glyphs drawn on the same grammar in the site's sprite for the
 * docs' section names that no command fits. Both kinds take `currentColor`
 * and the size `--sw-glyph-size` (styles/site/glyph.css).
 *
 * Markup, for Solid (components/Glyph.tsx) and for static HTML alike:
 * - a core glyph: `<span aria-hidden="true" class="sw-glyph" style="…">`, the
 *   style placing the sheet on its cell ({@link glyphMarkup});
 * - a site glyph: `<svg aria-hidden="true" class="sw-glyph"><use href="…"/></svg>`.
 */

/** A command glyph of the core's icon sheet. */
export type CoreGlyphName = keyof typeof coreSheet.icons;

type SiteGlyphIcon = Extract<IconName, `glyph-${string}`>;

/** A site-only glyph: its sprite symbol's name without the `glyph-` prefix. */
export type SiteGlyphName = SiteGlyphIcon extends `glyph-${infer Name}` ? Name : never;

/** A glyph the site can draw: a core command glyph, or a site-only one (`site:<name>`). */
export type GlyphName = CoreGlyphName | `site:${SiteGlyphName}`;

/** A cell's offset in the sheet, in glyph sizes: the sheet's pitch over its cell. */
const PITCH = coreSheet.pitch / coreSheet.cell;

/** How a glyph is drawn: a cropped mask of the core's sheet, or a sprite symbol. */
export type GlyphMarkup =
  | { readonly kind: "sheet"; readonly style: string }
  | { readonly kind: "sprite"; readonly href: string };

function is_core(name: GlyphName): name is CoreGlyphName {
  return !name.startsWith("site:");
}

/** Whether a name a page writes, such as `<Excel glyph>`, is a glyph the site can draw. */
export function isGlyphName(name: string): name is GlyphName {
  if (!name.startsWith("site:")) return Object.hasOwn(coreSheet.icons, name);
  const icon = `glyph-${name.slice("site:".length)}`;
  return ICON_NAMES.some((known) => known === icon);
}

export function glyphMarkup(name: GlyphName): GlyphMarkup {
  if (!is_core(name)) {
    return { kind: "sprite", href: iconHref(`glyph-${name.slice("site:".length)}` as IconName) };
  }
  const cell = coreSheet.icons[name];
  return {
    kind: "sheet",
    style: `--sw-glyph-x:${-cell.column * PITCH};--sw-glyph-y:${-cell.row * PITCH}`,
  };
}
