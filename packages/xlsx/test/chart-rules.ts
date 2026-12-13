/**
 * The elements a chart part Sheetwrite writes must hold because Excel reads
 * their absence its own way (verified in Excel 16.0.20625): it rounds the
 * chart's corners, smooths line and scatter series, gives them automatic
 * markers and its own line width, draws a scatter series's line, draws
 * negative bars without their fill, and lays bars out with gap width 150 and
 * no overlap. Charts kept from an imported file are left as they came.
 */

import { type XmlElement, xmlChild, xmlChildren, xmlLocalName } from "../src/xml.js";
import { type Files, partXml } from "./table-rules.js";

const WRITTEN_CHART = /^xl\/charts\/sheetwrite-chart[^/]*\.xml$/u;

/** Problems of one series `series` of plot `plot`. */
function series_problems(name: string, plot: string, series: XmlElement): string[] {
  const problems: string[] = [];
  const missing = (element: string) =>
    problems.push(`${name}: a ${plot} series has no c:${element}`);
  if (plot === "lineChart" || plot === "scatterChart") {
    if (!xmlChild(series, "smooth")) missing("smooth");
    const marker = xmlChild(series, "marker");
    if (!marker || !xmlChild(marker, "symbol")) missing("marker with a c:symbol");
    const line = xmlChild(xmlChild(series, "spPr") ?? series, "ln");
    if (!line) missing("spPr line");
  }
  if (plot === "barChart" && !xmlChild(series, "invertIfNegative")) missing("invertIfNegative");
  return problems;
}

/** Problems with the chart parts Sheetwrite wrote in `files`. */
export function chartPartProblems(files: Files): string[] {
  const problems: string[] = [];
  for (const name of Object.keys(files)) {
    if (!WRITTEN_CHART.test(name)) continue;
    const space = partXml(files, name);
    if (!space) continue;
    if (!xmlChild(space, "roundedCorners")) problems.push(`${name}: no c:roundedCorners`);
    const plot_area = xmlChild(xmlChild(space, "chart") ?? space, "plotArea");
    for (const plot of plot_area?.children ?? []) {
      const kind = xmlLocalName(plot.name);
      if (kind === "barChart") {
        for (const element of ["gapWidth", "overlap"]) {
          if (!xmlChild(plot, element)) problems.push(`${name}: a barChart has no c:${element}`);
        }
      }
      if (kind === "lineChart" && !xmlChild(plot, "marker")) {
        problems.push(`${name}: a lineChart has no c:marker`);
      }
      for (const series of xmlChildren(plot, "ser")) {
        problems.push(...series_problems(name, kind, series));
      }
    }
  }
  return problems;
}
