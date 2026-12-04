import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";

// Installs the charts add-on with a static import, as an app does at startup.
// Its chart drawing code must still load lazily, outside charts.js.
await initSheetwrite({ addons: [chartsAddon()] });
