import type { IconName } from "./icon-names.ts";

/**
 * Where the site serves the sprite: one file every page shares, under
 * `/assets/`, whose files a browser keeps for a year without asking again.
 * The name carries the first eight hex digits of the SHA-256 of `sprite.svg`,
 * so a changed sprite has a new address; `test/icons.test.ts` fails with the
 * name to write here when the two differ.
 */
export const ICON_SPRITE_PATH = "/assets/site-icons-84610c70.svg";

/**
 * The `<use href>` of one icon: its symbol in the sprite file. A page carries
 * only the references, the browser draws them without script, and colour
 * and the accent (`--sw-icon-accent`) are inherited into the symbol. Solid,
 * React, Vue and Svelte icons and the Markdown pipeline all read it from here.
 */
export function iconHref(name: IconName): string {
  return `${ICON_SPRITE_PATH}#${name}`;
}
