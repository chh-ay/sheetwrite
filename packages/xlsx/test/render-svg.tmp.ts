// Renders every chart of an XLSX file with Sheetwrite's chart renderer, as Sheetwrite imports it.
// Usage (from a checkout root, copied to packages/xlsx/test/): bun --preload ./test-setup.ts <this> in.xlsx out.json
import {
  fromXlsxWorkbook,
  initSheetwrite,
  resolveChartView,
  SheetwriteStore,
} from "@sheetwrite/core";

import { renderChartSvg } from "../../charts/src/svg.js";
import { xlsxAddon } from "../src/index.js";

const [input, output] = process.argv.slice(2);
if (input === undefined || output === undefined)
  throw new Error("usage: render-svg in.xlsx out.json");
await initSheetwrite({ addons: [xlsxAddon()] });
const snapshot = await fromXlsxWorkbook(new Uint8Array(await Bun.file(input).arrayBuffer()), {
  resourceLimits: { maxArchiveEntries: 100_000 },
});
const store = SheetwriteStore.fromSnapshot(snapshot);
const rendered: {
  sheet: string;
  name: string;
  width: number;
  height: number;
  svg: string;
  chart: unknown;
}[] = [];
for (const sheet of snapshot.sheets) {
  for (const chart of sheet.charts ?? []) {
    const view = resolveChartView(store, sheet.id, chart.id);
    if (view === null) throw new Error(`chart ${chart.id} has no view`);
    const size = { width: chart.anchor.width, height: chart.anchor.height };
    // Older checkouts ignore the option; newer ones draw in the workbook theme's colors.
    const options = {
      themeColors: (snapshot.workbook as { themeColors?: unknown }).themeColors,
    } as Parameters<typeof renderChartSvg>[2];
    rendered.push({
      sheet: sheet.name,
      name: chart.id,
      ...size,
      svg: renderChartSvg(view, size, options).outerHTML,
      chart,
    });
  }
}
await Bun.write(output, JSON.stringify(rendered));
