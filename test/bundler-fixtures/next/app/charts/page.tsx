"use client";

import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";
import { useEffect } from "react";

// Installs the charts add-on with a static import, as an app does at startup.
// Its chart drawing code must still load lazily, outside this page's initial chunks.
export default function ChartsPage() {
  useEffect(() => {
    void initSheetwrite({ addons: [chartsAddon()] });
  }, []);
  return <output data-sheetwrite-charts />;
}
