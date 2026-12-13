"use client";

import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";
import { useEffect, useState } from "react";

// Installs the charts add-on with a static import, as an app does at startup,
// and also imports the package root on demand, as a lazy route would. The chart
// drawing code must still load lazily, outside this page's initial chunks.
export default function ChartsPage() {
  const [loaded, setLoaded] = useState("no");
  useEffect(() => {
    void initSheetwrite({ addons: [chartsAddon()] });
  }, []);
  return (
    <button
      type="button"
      onClick={async () => {
        const charts = await import("@sheetwrite/charts");
        setLoaded(String(typeof charts.createChartViewCache === "function"));
      }}
    >
      Load charts: {loaded}
    </button>
  );
}
