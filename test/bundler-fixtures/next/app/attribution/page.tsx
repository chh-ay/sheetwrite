"use client";

import { createGrid } from "@sheetwrite/core";

export default function AttributionPage() {
  return <output data-sheetwrite-attribution>{createGrid.name}</output>;
}
