import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";

// Installs the charts add-on with a static import, as an app does at startup,
// and also imports the package root on demand, as a lazy route would. The chart
// drawing code must still load lazily, outside charts.js.
await initSheetwrite({ addons: [chartsAddon()] });
document.addEventListener(
  "click",
  async () => {
    const charts = await import("@sheetwrite/charts");
    document.body.dataset.charts = String(typeof charts.createChartViewCache === "function");
  },
  { once: true },
);
