import type { Product } from "./order.js";

const GREEN = "#1f6f54";
const OAK = "#c98a4b";
const DARK = "#8a5a2b";
const RED = "#e2674a";
const SAND = "#f4c95d";

const fill = (color: string, path: string) => `<path fill="${color}" d="${path}"/>`;
const line = (color: string, path: string) =>
  `<path fill="none" stroke="${color}" stroke-width="3" d="${path}"/>`;
const circle = (color: string, x: number, y: number, r: number) =>
  `<circle cx="${x}" cy="${y}" r="${r}" fill="${color}"/>`;

/** The maker's sign, 64 by 64. */
export const SIGN = [
  fill(GREEN, "M0 0h64v64H0z"),
  fill(SAND, "M12 28h40v6H12zM17 34h5v18h-5zM42 34h5v18h-5z"),
  fill("#bfe6d4", "M32 8q12 6 0 18-12-12 0-18z"),
].join("");

/** A small drawing of each thing that is sold, 48 by 44. */
export const DRAWINGS: Readonly<Record<Product, string>> = {
  "Oak table": fill(OAK, "M4 16h40v5H4z") + fill(DARK, "M8 21h4v17H8zM36 21h4v17h-4z"),
  "Oak bench": fill(OAK, "M6 22h36v5H6z") + fill(DARK, "M10 27h4v11h-4zM34 27h4v11h-4z"),
  "Dining chair":
    fill(DARK, "M14 6h4v32h-4zM30 23h4v15h-4z") +
    fill(GREEN, "M14 21h20v5H14z") +
    fill(OAK, "M18 8h2v11h-2z"),
  "Desk lamp":
    fill(DARK, "M14 36h18v3H14z") + line(DARK, "M22 36V22l8-8") + fill(SAND, "M24 8l14 8-10 6z"),
  Bookshelf:
    fill(DARK, "M10 5h28v35H10z") +
    fill(OAK, "M13 8h22v8H13zM13 19h22v8H13zM13 30h22v7H13z") +
    fill(GREEN, "M15 9h3v7h-3zM22 20h3v7h-3z") +
    fill(RED, "M19 9h3v7h-3zM15 20h3v7h-3zM28 31h3v6h-3z"),
  "Wool rug":
    fill(RED, "M4 13h40v22H4z") + fill(SAND, "M9 18h30v12H9z") + fill(GREEN, "M24 19l8 5-8 5-8-5z"),
  "Wall mirror":
    circle(OAK, 24, 22, 16) + circle("#dfe8e2", 24, 22, 12) + line("#fff", "M17 26l12-10"),
  Cushion:
    fill(GREEN, "M9 11q15 4 30 0-3 13 0 26-15-4-30 0 3-13 0-26z") + fill(SAND, "M18 18h12v12H18z"),
  "Coat rack":
    fill(DARK, "M22 6h4v32h-4zM14 37h20v3H14z") +
    line(OAK, "M24 14l-10-5M24 14l10-5M24 20l-8-4M24 20l8-4"),
  Delivery:
    fill(GREEN, "M4 14h24v18H4z") +
    fill(RED, "M28 20h10l6 6v6H28z") +
    circle(DARK, 13, 34, 4) +
    circle(DARK, 35, 34, 4),
};
