import { expect, it } from "bun:test";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

import { ICON_SPRITE_PATH } from "../src/icons/icon-href.ts";
import { ICON_NAMES } from "../src/icons/icon-names.ts";

const SPRITE = readFileSync(new URL("../src/icons/sprite.svg", import.meta.url));
/** Hex digits of the sprite's hash that its file name carries. */
const HASH_LENGTH = 8;

it("names every icon in the sprite, in sprite order", () => {
  const ids = [...SPRITE.toString("utf8").matchAll(/<symbol id="([^"]+)"/g)].map(
    (symbol) => symbol[1],
  );
  expect(ids).toEqual([...ICON_NAMES]);
});

// The sprite is cached for a year under its address, so a changed sprite
// needs a new one: a reader with the old file would miss the new icons.
it("serves the sprite under a name that carries its content's hash", () => {
  const hash = createHash("sha256").update(SPRITE).digest("hex").slice(0, HASH_LENGTH);
  expect(ICON_SPRITE_PATH).toBe(`/assets/site-icons-${hash}.svg`);
});
