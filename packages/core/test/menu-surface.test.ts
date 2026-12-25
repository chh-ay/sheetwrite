import { expect, test } from "bun:test";

import { popupPosition } from "../src/menu-surface.js";

const room = { left: 0, top: 0, right: 400, bottom: 240 };

test("a popup a fraction too tall for both sides opens on the roomier one, inside the room", () => {
  // Zoomed cells stand between pixels: 155.4 px over this one, and 56.6 under it.
  const anchor = { left: 380, top: 155.4, bottom: 183.4 };
  const { left, top } = popupPosition(
    anchor,
    { width: 120, height: 156 },
    { side: "below", gap: 0 },
    room,
  );
  expect(top).toBe(0);
  expect(left).toBe(280);
});
