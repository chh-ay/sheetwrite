// Composes captures into one contact sheet PNG through the browser.
// Usage: node sheet.mjs <out.png> <columns> <cell width> <image|caption[|top height px]>…
// A third field shows only the image's top that many source pixels tall.
import { readFileSync } from "node:fs";
import { extname } from "node:path";

import { launch } from "./common.mjs";

const [out, columns_text, cell_width_text, ...cells] = process.argv.slice(2);
const columns = Number(columns_text);
const cell_width = Number(cell_width_text);

const escape_html = (text) =>
  text.replace(/[&<>"]/g, (character) => `&#${character.charCodeAt(0)};`);

const figures = cells.map((cell) => {
  const [image, caption = image, top_height] = cell.split("|");
  const type = extname(image) === ".jpg" ? "jpeg" : "png";
  const source = `data:image/${type};base64,${readFileSync(image).toString("base64")}`;
  const crop = top_height ? ` data-top="${Number(top_height)}"` : "";
  return `<figure><div class="frame"${crop}><img src="${source}"></div><figcaption>${escape_html(caption)}</figcaption></figure>`;
});

const html = `<!doctype html><style>
body { margin: 0; padding: 12px; background: #e9e9ec; font: 13px system-ui, sans-serif; }
main { display: grid; grid-template-columns: repeat(${columns}, ${cell_width}px); gap: 12px; align-items: start; }
figure { margin: 0; background: #fff; padding: 6px; border-radius: 6px; box-shadow: 0 1px 2px #0002; }
.frame { overflow: hidden; border: 1px solid #ccc; }
img { display: block; width: 100%; height: auto; }
figcaption { margin-top: 4px; color: #222; }
</style><main>${figures.join("")}</main><script>
for (const frame of document.querySelectorAll(".frame[data-top]")) {
  const image = frame.querySelector("img");
  const fit = () => { frame.style.height = (Number(frame.dataset.top) * image.clientWidth / image.naturalWidth) + "px"; };
  if (image.complete) fit(); else image.addEventListener("load", fit);
}
</script>`;

const browser = await launch("chromium");
const page = await browser.newPage({ viewport: { width: 400, height: 300 }, deviceScaleFactor: 1 });
await page.setContent(html, { waitUntil: "load" });
await page.screenshot({ path: out, fullPage: true });
await browser.close();
