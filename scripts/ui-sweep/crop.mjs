// Crops a capture and scales it up, to read small details.
// Usage: node crop.mjs <in.png> <out.png> <x> <y> <width> <height> [scale]
import { readFileSync } from "node:fs";
import { extname } from "node:path";

import { launch } from "./common.mjs";

const [input, out, x, y, width, height, scale = "2"] = process.argv.slice(2);
const type = extname(input) === ".jpg" ? "jpeg" : "png";
const source = `data:image/${type};base64,${readFileSync(input).toString("base64")}`;
const browser = await launch("chromium");
const page = await browser.newPage({
  viewport: { width: Number(width), height: Number(height) },
  deviceScaleFactor: Number(scale),
});
await page.setContent(
  `<body style="margin:0;overflow:hidden"><img src="${source}" style="position:absolute;left:-${x}px;top:-${y}px;image-rendering:pixelated"></body>`,
  { waitUntil: "load" },
);
await page.screenshot({ path: out });
await browser.close();
