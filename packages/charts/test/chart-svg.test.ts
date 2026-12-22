import { beforeAll, describe, expect, it } from "bun:test";

import {
  type ChartDefinition,
  type ChartKind,
  type ChartView,
  initSheetwrite,
} from "@sheetwrite/core";

import { renderChartSvg } from "../src/svg.js";
import { thinToPixels } from "../src/thin.js";
import { tickScale } from "../src/ticks.js";
import { chartView, seriesView } from "./fixtures.js";

const SIZE = { width: 400, height: 300 };
const render = (view: ChartView) => renderChartSvg(view, SIZE);

beforeAll(async () => {
  await initSheetwrite();
});

function texts(svg: Element, selector: string): string[] {
  return [...svg.querySelectorAll(selector)].map((node) => node.textContent ?? "");
}

function number_attribute(node: Element | null | undefined, name: string): number {
  const value = node?.getAttribute(name);
  if (value === null || value === undefined) throw new Error(`Missing attribute ${name}`);
  return Number(value);
}

/** Every coordinate pair of an `M x yL x y…` path. */
function path_points(d: string | null | undefined): Array<[number, number]> {
  return [...(d ?? "").matchAll(/[ML](-?[\d.e-]+) (-?[\d.e-]+)/g)].map((match) => [
    Number(match[1]),
    Number(match[2]),
  ]);
}

describe("renderChartSvg", () => {
  const SALES = seriesView("Sales", [3, 5, 2], { categories: ["Jan", "Feb", "Mar"] });

  it.each<[ChartKind, string, number]>([
    ["area", ".sheetwrite-chart-area", 1],
    ["doughnut", ".sheetwrite-chart-slice", 3],
  ])("draws a %s chart with its marks", (kind, selector, count) => {
    expect(render(chartView(kind, [SALES])).querySelectorAll(selector)).toHaveLength(count);
  });

  // Excel 16.0.20625 borders each slice with 1.5 pt of the background color.
  it("borders pie slices with Excel's 1.5 pt gap", () => {
    const pie = render(chartView("pie", [SALES]));
    const slices = [...pie.querySelectorAll(".sheetwrite-chart-slice")];
    expect(slices.length).toBeGreaterThan(0);
    for (const slice of slices) expect(slice.getAttribute("stroke-width")).toBe("2");
  });

  // Excel 16.0.20625 draws no automatic labels on a pie, a ring per doughnut series from the
  // inside out, and a 75% hole without `c:holeSize`.
  it("draws a pie without automatic labels and a doughnut ring per series at Excel's hole", () => {
    const pie = render(chartView("pie", [SALES]));
    expect(pie.querySelectorAll("text:not(title):not(desc)").length).toBe(
      pie.querySelectorAll(".sheetwrite-chart-legend text").length,
    );

    const radii = (hole_size?: number) => {
      const doughnut = render(
        chartView("doughnut", [seriesView("Inner", [5]), seriesView("Outer", [4])], {
          ...(hole_size === undefined ? {} : { holeSize: hole_size }),
        }),
      );
      const paths = [...doughnut.querySelectorAll(".sheetwrite-chart-slice")];
      const found = paths.flatMap((path) =>
        [...(path.getAttribute("d") ?? "").matchAll(/a([\d.]+) /g)].map((match) =>
          Number(match[1]),
        ),
      );
      return [...new Set(found)].toSorted((left, right) => left - right);
    };
    const ratio = (part: number, whole: number) => Number((part / whole).toFixed(3));
    const [hole = 0, middle = 0, outer = 1] = radii();
    expect(ratio(hole, outer)).toBe(0.75);
    expect(ratio(middle, outer)).toBe(0.875);
    const [small = 0, , large = 1] = radii(50);
    expect(ratio(small, large)).toBe(0.5);
  });

  it("lays bars along the category axis for column charts and across it for bar charts", () => {
    const sizes = (kind: ChartKind, name: string) =>
      [...render(chartView(kind, [SALES])).querySelectorAll(".sheetwrite-chart-bar")].map((rect) =>
        number_attribute(rect, name),
      );
    const [jan = 0, feb = 0, mar = 0] = sizes("column", "height");
    const [jan_width = 0, feb_width = 0] = sizes("bar", "width");

    expect(feb > jan && jan > mar).toBe(true);
    expect(feb_width).toBeGreaterThan(jan_width);
    expect(new Set(sizes("bar", "height")).size).toBe(1);
  });

  it("draws each series of a column chart with more categories than pixels as one path of its bars", () => {
    const values = Array.from({ length: 1_000 }, (_, index) => (index % 7) + 1);
    const gaps = values.map((value, index) => (index % 2 === 0 ? value : null));
    const svg = render(
      chartView("column", [seriesView("Dense", values), seriesView("Gaps", gaps)]),
    );

    expect(svg.querySelectorAll(".sheetwrite-chart-bar")).toHaveLength(0);
    const [dense, sparse] = [...svg.querySelectorAll(".sheetwrite-chart-bars")].map((path) => [
      ...(path.getAttribute("d") ?? "").matchAll(
        /M(-?[\d.e-]+) (-?[\d.e-]+)h(-?[\d.e-]+)v(-?[\d.e-]+)h(-?[\d.e-]+)Z/g,
      ),
    ]);
    // One closed rectangle per value; a gap draws nothing.
    expect(dense).toHaveLength(1_000);
    expect(sparse).toHaveLength(500);
    // Bars stand on one baseline, as tall as their values, side by side in value order.
    const height = (index: number) => Number(dense?.[index]?.[4]);
    const bottom = (index: number) => Number(dense?.[index]?.[2]) + height(index);
    expect(height(6) / height(0)).toBeCloseTo(7);
    expect(bottom(6)).toBeCloseTo(bottom(0));
    expect(Number(dense?.[1]?.[1])).toBeGreaterThan(Number(dense?.[0]?.[1]));
  });

  it("names the chart, describes its series, and draws axis titles and the legend", () => {
    const axes = { xTitle: "Month", yTitle: "Units" };
    const series = [SALES, seriesView("Cost", [1, 2])];
    const svg = render(chartView("line", series, { title: "Revenue", axes, legend: "left" }));

    expect(svg.getAttribute("role")).toBe("img");
    expect(svg.querySelector("title")?.textContent).toBe("Revenue (Line chart)");
    expect(svg.querySelector("desc")?.textContent).toBe(
      "Series: Sales (3 points), Cost (2 points).",
    );
    expect(texts(svg, ".sheetwrite-chart-title")).toEqual(["Revenue"]);
    expect(texts(svg, ".sheetwrite-chart-axis-title")).toEqual(["Month", "Units"]);
    const legend = svg.querySelector(".sheetwrite-chart-legend");
    expect(legend?.getAttribute("data-placement")).toBe("left");
    expect(texts(svg, ".sheetwrite-chart-legend-item text")).toEqual(["Sales", "Cost"]);
  });

  // Excel's value axis is linked to the source format of the first series,
  // so a General first series keeps General ticks even when a later series
  // is a percentage.
  it("labels value ticks with the first series' format, also when it is General", () => {
    const share = seriesView("Share", [0.27, 0.15], { numberFormats: ["0%", "0%"] });
    const svg = render(chartView("column", [seriesView("Sum of Amount", [180, 95]), share]));
    const ticks = texts(svg, ".sheetwrite-chart-value-axis text");

    expect(ticks.length).toBeGreaterThan(1);
    expect(ticks.filter((tick) => tick.includes("%"))).toEqual([]);
    expect(ticks.at(-1)).toBe("200");
  });

  describe("multi-level category labels", () => {
    const level_labels = (svg: Element, level: number): Element[] => [
      ...svg.querySelectorAll(`.sheetwrite-chart-category-axis text[data-level="${level}"]`),
    ];
    const contents = (nodes: Element[]) => nodes.map((node) => node.textContent);
    const is_upward = (node: Element) => node.getAttribute("transform")?.startsWith("rotate(-90");

    it("draws the outer labels of a bar chart left of the inner labels, reading upward", () => {
      const regions = seriesView("Sales", [3, 5, 2, 4], {
        categories: ["Retail", "Online", "Retail", "Online"],
        categoryLevels: [
          { labels: ["East", null, "West", null], formats: [null, null, null, null] },
        ],
      });
      const svg = render(chartView("bar", [regions]));
      const inner = level_labels(svg, 0);
      const outer = level_labels(svg, 1);
      const inner_middle = (number_attribute(inner[0], "y") + number_attribute(inner[1], "y")) / 2;
      const dividers = [...svg.querySelectorAll(".sheetwrite-chart-category-dividers line")];

      // A bar chart runs its categories bottom up, so West is drawn first, at the top.
      expect(contents(outer)).toEqual(["West", "East"]);
      expect(outer.every(is_upward)).toBe(true);
      expect(number_attribute(outer[0], "x")).toBeLessThan(number_attribute(inner[0], "x"));
      expect(number_attribute(outer[0], "y")).toBeCloseTo(inner_middle);
      expect(dividers.every((line) => line.getAttribute("y1") === line.getAttribute("y2"))).toBe(
        true,
      );
    });

    it("turns crowded inner labels to read upward and keeps the outer labels level", () => {
      const categories = Array.from({ length: 20 }, (_, index) => `Region ${index + 1}`);
      const groups = categories.map((_, index) =>
        index % 10 === 0 ? `Group ${index / 10 + 1}` : null,
      );
      const series = seriesView(
        "Sales",
        categories.map(() => 1),
        { categories, categoryLevels: [{ labels: groups, formats: groups.map(() => null) }] },
      );
      const svg = render(chartView("column", [series]));
      const inner = level_labels(svg, 0);
      const outer = level_labels(svg, 1);

      expect(contents(inner)).toEqual(categories);
      expect(inner.every(is_upward)).toBe(true);
      expect(contents(outer)).toEqual(["Group 1", "Group 2"]);
      expect(outer.some(is_upward)).toBe(false);
    });

    it("wraps an outer label onto more lines when its group is narrow", () => {
      const labels = ["North East", "South", null, null, null, null, null, null];
      const series = seriesView("Sales", [1, 1, 1, 1, 1, 1, 1, 1], {
        categories: ["a", "b", "c", "d", "e", "f", "g", "h"],
        categoryLevels: [{ labels, formats: labels.map(() => null) }],
      });
      const outer = level_labels(render(chartView("column", [series])), 1);
      const [north, east] = outer;

      expect(contents(outer)).toEqual(["North", "East", "South"]);
      expect(number_attribute(east, "x")).toBe(number_attribute(north, "x"));
      expect(number_attribute(east, "y")).toBeGreaterThan(number_attribute(north, "y"));
    });
  });

  // A wide bar chart keeps its value-axis labels apart.
  describe("value-axis labels", () => {
    /** The renderer's font size, and its estimate of a glyph's width as a share of it. */
    const FONT_SIZE = 11;
    const GLYPH_WIDTH_RATIO = 0.6;
    /**
     * A browser's text box is taller than the font size: it runs about this
     * share of it above and below a centered label, and below the baseline of
     * other labels. The boxes here use these generous heights so labels that
     * merely touch count as overlapping.
     */
    const CENTERED_HALF_HEIGHT = 0.6;
    const DESCENT = 0.25;
    /** Every 40 px from 200 to 2,600: tick rounding packs labels tightest at some widths only. */
    const LENGTHS = Array.from({ length: 61 }, (_, index) => 200 + index * 40);
    const MONEY = ["$#,##0", "$#,##0", "$#,##0"];
    const REVENUE = seriesView("Revenue", [1_234_567, 2_345_678, 987_654], {
      categories: ["Americas", "APAC", "EMEA"],
      numberFormats: MONEY,
    });
    const SPEND = seriesView("Revenue", [3, 5, 2], {
      categories: [1_250_000, 2_500_000, 4_750_000],
      categoryFormats: MONEY,
    });

    interface LabelBox {
      text: string;
      left: number;
      right: number;
      top: number;
      bottom: number;
    }

    /** The box of an unrotated label from its anchor, baseline and estimated width. */
    function label_box(node: Element): LabelBox {
      const text = node.textContent ?? "";
      const width = text.length * FONT_SIZE * GLYPH_WIDTH_RATIO;
      const x = number_attribute(node, "x");
      const y = number_attribute(node, "y");
      const anchor = node.getAttribute("text-anchor");
      const left = anchor === "start" ? x : anchor === "end" ? x - width : x - width / 2;
      const centered = node.getAttribute("dominant-baseline") === "central";
      return {
        text,
        left,
        right: left + width,
        top: centered ? y - FONT_SIZE * CENTERED_HALF_HEIGHT : y - FONT_SIZE,
        bottom: centered ? y + FONT_SIZE * CENTERED_HALF_HEIGHT : y + FONT_SIZE * DESCENT,
      };
    }

    function horizontal_spans(svg: Element, selector: string): Array<[number, number]> {
      return [...svg.querySelectorAll(selector)]
        .map(label_box)
        .map((box): [number, number] => [box.left, box.right]);
    }

    function vertical_spans(svg: Element, selector: string): Array<[number, number]> {
      return [...svg.querySelectorAll(selector)]
        .map(label_box)
        .map((box): [number, number] => [box.top, box.bottom])
        .sort(([top], [other_top]) => top - other_top);
    }

    function expect_apart(spans: Array<[number, number]>, end: number): void {
      expect(spans.length).toBeGreaterThan(0);
      spans.slice(1).forEach(([start], index) => {
        expect(start).toBeGreaterThanOrEqual(spans[index]?.[1] ?? Number.POSITIVE_INFINITY);
      });
      expect(spans[0]?.[0]).toBeGreaterThanOrEqual(0);
      expect(spans.at(-1)?.[1]).toBeLessThanOrEqual(end);
    }

    it.each<[ChartKind, ChartView, string]>([
      ["bar", chartView("bar", [REVENUE]), ".sheetwrite-chart-value-axis text"],
      ["scatter", chartView("scatter", [SPEND]), ".sheetwrite-chart-category-axis text"],
    ])("keeps the %s chart's horizontal value labels apart at every width", (_, view, selector) => {
      const counts = LENGTHS.map((width) => {
        const spans = horizontal_spans(renderChartSvg(view, { width, height: 300 }), selector);
        expect_apart(spans, width);
        return spans.length;
      });

      // Wider charts still get more labels, not just the two ends.
      expect(counts.at(-1)).toBeGreaterThan(counts[0] ?? 0);
      expect(counts.at(-1)).toBeGreaterThan(2);
    });

    it("keeps the column chart's vertical value labels apart at every height", () => {
      for (const height of LENGTHS) {
        const svg = renderChartSvg(chartView("column", [REVENUE]), { width: 400, height });
        expect_apart(vertical_spans(svg, ".sheetwrite-chart-value-axis text"), height);
      }
    });

    /** A year of monthly revenue: category labels wider than their bands on narrow charts. */
    const MONTHLY = seriesView(
      "Revenue",
      [532, 508, 579, 557, 518, 494, 545, 573, 629, 691, 764, 838].map((value) => value * 1_000),
      {
        categories: Array.from(
          { length: 12 },
          (_, month) => `2026-${String(month + 1).padStart(2, "0")}`,
        ),
        numberFormats: Array.from({ length: 12 }, () => "$#,##0"),
      },
    );

    // Where the axes meet, a scatter chart's lowest y label sits beside its
    // first x label, and a column chart's $0 beside its first category.
    it.each<[ChartKind, ChartView]>([
      ["scatter", chartView("scatter", [SPEND])],
      ["column", chartView("column", [MONTHLY])],
    ])("keeps the %s chart's labels apart where the axes meet, at every width", (_, view) => {
      for (const width of LENGTHS) {
        const svg = renderChartSvg(view, { width, height: 300 });
        const boxes = [
          ...svg.querySelectorAll(
            ".sheetwrite-chart-value-axis text, .sheetwrite-chart-category-axis text",
          ),
        ].map(label_box);
        const touching = boxes.flatMap((box, index) =>
          boxes
            .slice(index + 1)
            .filter(
              (other) =>
                box.left < other.right &&
                other.left < box.right &&
                box.top < other.bottom &&
                other.top < box.bottom,
            )
            .map((other) => `${box.text} / ${other.text} at ${width} px`),
        );

        expect(touching).toEqual([]);
        expect(boxes.every((box) => box.left >= 0 && box.right <= width)).toBe(true);
      }
    });
  });

  it("leaves a gap for each null value and notes a truncated series", () => {
    const sales = seriesView("Sales", [1, null, 3, 4, null], { truncated: true });
    const svg = render(chartView("line", [sales]));
    const lines = svg.querySelectorAll(".sheetwrite-chart-line");
    const columns = render(chartView("column", [seriesView("Sales", [1, null, 3])]));

    // The first point stands alone between gaps, so it is a marker, not a segment.
    expect(lines).toHaveLength(1);
    expect(path_points(lines[0]?.getAttribute("d"))).toHaveLength(2);
    expect(svg.querySelectorAll(".sheetwrite-chart-point")).toHaveLength(1);
    expect(columns.querySelectorAll(".sheetwrite-chart-bar")).toHaveLength(2);
    expect(texts(svg, ".sheetwrite-chart-note").join(" ")).toContain("Not all points are shown");
  });

  it("places scatter points at their numeric x categories", () => {
    const growth = seriesView("Growth", [1, 2, 3], { categories: [0, 10, 100] });
    const markers = render(chartView("scatter", [growth])).querySelector(
      ".sheetwrite-chart-markers",
    );
    // Each automatic circle marker starts at its left edge, so the starts are spaced as the centers are.
    const [first = 0, second = 0, third = 0] = path_points(markers?.getAttribute("d")).map(
      ([x]) => x,
    );

    expect((third - second) / (second - first)).toBeCloseTo(9);
  });

  it("draws a dense line with at most two points per pixel and keeps its extremes", () => {
    const values = Array.from({ length: 10_000 }, (_, index) => Math.sin(index / 50));
    values[4_321] = 100;
    values[7_654] = -100;
    const svg = render(chartView("line", [seriesView("Signal", values)]));
    const ys = path_points(svg.querySelector(".sheetwrite-chart-line")?.getAttribute("d")).map(
      ([, y]) => y,
    );
    const top = Math.min(...ys);
    const bottom = Math.max(...ys);

    expect(ys.length).toBeLessThanOrEqual(SIZE.width * 2);
    // The spike is the top of the plot and the dip is the bottom, so both extremes survived.
    expect(ys.filter((y) => y === top || y === bottom)).toHaveLength(2);
    expect(bottom - top).toBeGreaterThan(SIZE.height / 2);
  });

  describe("format", () => {
    const SOURCE = { sheet: "s", start: { row: 0, col: 0 }, end: { row: 2, col: 0 } };
    const COST = seriesView("Cost", [2, 4, 1], { categories: ["Jan", "Feb", "Mar"] });

    it("colors series from the palette and from their own fill, line and markers", () => {
      const columns = render(
        chartView("column", [SALES, COST], {
          colors: "colorful3",
          series: [
            {
              values: SOURCE,
              fill: "#1f6fd1",
              line: { color: "accent4", width: 1.5, dash: "dash" },
            },
            { values: SOURCE },
          ],
        }),
      );
      const [own, automatic] = columns.querySelectorAll(".sheetwrite-chart-series");
      expect(own?.getAttribute("fill")).toBe("#1f6fd1");
      expect(own?.getAttribute("stroke")).toBe(
        "var(--sheetwrite-chart-4, var(--sheetwrite-chart-default-4))",
      );
      // 1.5 points are 2 pixels; a dash is 4 widths on and 3 off.
      expect(own?.getAttribute("stroke-width")).toBe("2");
      expect(own?.getAttribute("stroke-dasharray")).toBe("8 6");
      // Colorful Palette 3 runs Accent 2, 4 and 6.
      expect(automatic?.getAttribute("fill")).toBe(
        "var(--sheetwrite-chart-4, var(--sheetwrite-chart-default-4))",
      );

      const lines = render(
        chartView("line", [SALES, COST], {
          colors: "monochromatic1",
          series: [
            { values: SOURCE, marker: { symbol: "diamond", size: 6 } },
            { values: SOURCE, line: { color: "none" } },
          ],
        }),
      );
      const paths = lines.querySelectorAll(".sheetwrite-chart-line");
      expect(paths).toHaveLength(1);
      expect(paths[0]?.getAttribute("stroke")).toContain("var(--sheetwrite-chart-1,");
      const markers = lines.querySelectorAll(".sheetwrite-chart-markers");
      expect(markers).toHaveLength(1);
      expect(markers[0]?.getAttribute("d")?.match(/M/g)).toHaveLength(3);
    });

    it("draws data labels with their parts and number format", () => {
      const labels = (view: ChartView) => texts(render(view), ".sheetwrite-chart-data-labels text");

      expect(
        labels(chartView("column", [SALES], { dataLabels: { value: true, numberFormat: "0.0" } })),
      ).toEqual(["3.0", "5.0", "2.0"]);
      // A series's own labels replace the chart's.
      expect(
        labels(
          chartView("line", [SALES], {
            dataLabels: { value: true },
            series: [{ values: SOURCE, dataLabels: { seriesName: true, category: true } }],
          }),
        ),
      ).toEqual(["Sales, Jan", "Sales, Feb", "Sales, Mar"]);
      expect(
        labels(chartView("pie", [SALES], { dataLabels: { category: true, percent: true } })),
      ).toEqual(["Jan, 30%", "Feb, 50%", "Mar, 20%"]);
    });

    it("puts a column's label above its top at Outside End and inside it at Center", () => {
      const label_y = (position: "outsideEnd" | "center") =>
        number_attribute(
          render(
            chartView("column", [SALES], { dataLabels: { value: true, position } }),
          ).querySelector(".sheetwrite-chart-data-labels text"),
          "y",
        );
      const bar = render(chartView("column", [SALES])).querySelector(".sheetwrite-chart-bar");
      const top = number_attribute(bar, "y");

      expect(label_y("outsideEnd")).toBeLessThan(top);
      expect(label_y("center")).toBeGreaterThan(top);
    });

    it("uses the axis bounds, major unit, number format and gridlines", () => {
      const svg = render(
        chartView("column", [SALES], {
          axes: {
            x: { majorGridlines: true },
            y: { min: 0, max: 50, majorUnit: 10, numberFormat: "0.0", minorGridlines: true },
          },
        }),
      );

      expect(texts(svg, ".sheetwrite-chart-value-axis text")).toEqual([
        "0.0",
        "10.0",
        "20.0",
        "30.0",
        "40.0",
        "50.0",
      ]);
      // Excel's minor unit is a fifth of the major unit.
      expect(svg.querySelectorAll(".sheetwrite-chart-minor-gridlines line")).toHaveLength(20);
      expect(svg.querySelectorAll(".sheetwrite-chart-category-gridlines line").length).toBe(4);
      const bare = render(chartView("column", [SALES], { axes: { y: { majorGridlines: false } } }));
      expect(bare.querySelectorAll(".sheetwrite-chart-value-axis line")).toHaveLength(0);
    });

    it("fills and borders the chart area and the plot area", () => {
      const svg = render(
        chartView("column", [SALES], {
          chartArea: { fill: "#fafafa", line: { color: "accent2", width: 0.75 } },
          plotArea: { fill: "accent1", line: { color: "none" } },
        }),
      );
      const chart_area = svg.querySelector(".sheetwrite-chart-chart-area");
      const plot_area = svg.querySelector(".sheetwrite-chart-plot-area");

      expect(chart_area?.getAttribute("fill")).toBe("#fafafa");
      expect(chart_area?.getAttribute("stroke")).toBe(
        "var(--sheetwrite-chart-2, var(--sheetwrite-chart-default-2))",
      );
      expect(chart_area?.getAttribute("stroke-width")).toBe("1");
      expect(plot_area?.getAttribute("fill")).toBe(
        "var(--sheetwrite-chart-1, var(--sheetwrite-chart-default-1))",
      );
      expect(plot_area?.getAttribute("stroke")).toBe("none");
      expect(
        render(chartView("column", [SALES])).querySelector(".sheetwrite-chart-plot-area"),
      ).toBe(null);
    });

    // Excel 16.0.20625's default chart: 9 pt #595959 text, a 14 pt title, plain data labels and
    // a 0.75 pt border in the gridlines' grey.
    it("draws Excel's chart text and chart area border", () => {
      const svg = render(
        chartView("column", [SALES], { title: "Sales", dataLabels: { value: true } }),
      );
      const chart_area = svg.querySelector(".sheetwrite-chart-chart-area");

      expect(svg.getAttribute("fill")).toBe("var(--sheetwrite-color-text-secondary, #595959)");
      expect(svg.querySelector(".sheetwrite-chart-value-axis")?.getAttribute("font-size")).toBe(
        "12",
      );
      expect(svg.querySelector(".sheetwrite-chart-title")?.getAttribute("font-size")).toBe(
        String(14 * (4 / 3)),
      );
      expect(svg.querySelector(".sheetwrite-chart-data-labels")?.getAttribute("stroke")).toBe(null);
      expect(chart_area?.getAttribute("stroke")).toBe("var(--sheetwrite-grid-line)");
      expect(chart_area?.getAttribute("stroke-width")).toBe("1");
    });

    it("draws the fonts of the chart, its title, axes, legend and data labels", () => {
      const svg = render(
        chartView("column", [SALES], {
          title: "Sales",
          text: { size: 12 },
          titleText: { size: 20, bold: true },
          axes: { y: { text: { color: "#ff0000" } } },
          legendText: { italic: true },
          dataLabels: { value: true },
        }),
      );
      const title = svg.querySelector(".sheetwrite-chart-title");
      const value_axis = svg.querySelector(".sheetwrite-chart-value-axis");
      const legend_text = svg.querySelector(".sheetwrite-chart-legend text");

      expect(title?.getAttribute("font-size")).toBe(String(20 * (4 / 3)));
      expect(title?.getAttribute("font-weight")).toBe("bold");
      expect(value_axis?.getAttribute("fill")).toBe("#ff0000");
      expect(value_axis?.getAttribute("font-size")).toBe("16");
      expect(svg.querySelector(".sheetwrite-chart-category-axis")?.getAttribute("font-size")).toBe(
        "16",
      );
      expect(legend_text?.getAttribute("font-style")).toBe("italic");
      expect(svg.querySelector(".sheetwrite-chart-data-labels")?.getAttribute("font-size")).toBe(
        "16",
      );
    });

    it("draws theme colors in the workbook theme's accents", () => {
      const svg = renderChartSvg(chartView("column", [SALES]), SIZE, {
        themeColors: {
          dark1: "#000000",
          light1: "#ffffff",
          dark2: "#44546a",
          light2: "#e7e6e6",
          accent1: "#4472c4",
          accent2: "#ed7d31",
          accent3: "#a5a5a5",
          accent4: "#ffc000",
          accent5: "#5b9bd5",
          accent6: "#70ad47",
          hyperlink: "#0563c1",
          followedHyperlink: "#954f72",
        },
      });

      expect(svg.style.getPropertyValue("--sheetwrite-chart-default-1")).toBe("#4472c4");
      expect(svg.querySelector(".sheetwrite-chart-series")?.getAttribute("fill")).toBe(
        "var(--sheetwrite-chart-1, var(--sheetwrite-chart-default-1))",
      );
    });

    // As Excel 16.0.20625 draws Chart Elements › Data Table.
    it("draws a data table under the plot: categories, then a row per series with its key", () => {
      const OTHER = seriesView("Other", [1, null, 4], { categories: ["Jan", "Feb", "Mar"] });
      const svg = render(
        chartView("column", [SALES, OTHER], { dataTable: { legendKeys: true, outline: false } }),
      );
      const table = svg.querySelector(".sheetwrite-chart-data-table");

      expect(svg.querySelector(".sheetwrite-chart-category-axis")).toBe(null);
      expect(texts(svg, ".sheetwrite-chart-data-table text")).toEqual([
        "Jan",
        "Feb",
        "Mar",
        "Sales",
        "3",
        "5",
        "2",
        "Other",
        "1",
        "4",
      ]);
      expect(table?.querySelectorAll("rect")).toHaveLength(2);
      // No outline, as Excel draws it: one line between the two series rows
      // and two between the three categories, none under the category row.
      expect(table?.querySelector("path")?.getAttribute("d")?.match(/M/g)).toHaveLength(3);

      const bars = render(chartView("bar", [SALES, OTHER], { dataTable: {} }));
      expect(texts(bars, ".sheetwrite-chart-data-table text").slice(3, 5)).toEqual(["Other", "1"]);
      expect(bars.querySelectorAll(".sheetwrite-chart-data-table rect")).toHaveLength(0);
      expect(
        render(chartView("pie", [SALES], { dataTable: {} })).querySelector(
          ".sheetwrite-chart-data-table",
        ),
      ).toBe(null);
    });
  });
});

it("keeps a gap marker so a line thinned to pixels still breaks", () => {
  expect(thinToPixels([0, 0, 0, 0, 0, 0], [1, 2, null, null, 3, 4])).toEqual([0, 2, 5]);
});

// Excel 16.0.20625's legend, from `Chart.Export` pictures of charts it built.
describe("legend", () => {
  const NORTH = seriesView("North", [4, 6, 5, 8], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const SOUTH = seriesView("South", [3, 5, 7, 6], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const keys = (svg: Element) => [...svg.querySelectorAll(".sheetwrite-chart-legend-key")];
  const plot_right = (svg: Element) =>
    Math.max(
      ...[...svg.querySelectorAll(".sheetwrite-chart-bar")].map(
        (bar) => number_attribute(bar, "x") + number_attribute(bar, "width"),
      ),
    );

  it("keys a line series with a line, a scatter series with its marker and a column with a square", () => {
    expect(keys(render(chartView("line", [NORTH, SOUTH]))).map((key) => key.tagName)).toEqual([
      "path",
      "path",
    ]);
    const line = keys(render(chartView("line", [NORTH])))[0];
    const [[x0 = 0] = [], [x1 = 0] = []] = path_points(line?.getAttribute("d"));
    expect(x1 - x0).toBe(28);
    const scatter = keys(render(chartView("scatter", [NORTH])));
    expect(scatter).toHaveLength(1);
    expect(scatter[0]?.getAttribute("d")).toContain("a");
    const square = keys(render(chartView("column", [NORTH])))[0];
    expect([square?.tagName, square?.getAttribute("width")]).toEqual(["rect", "7"]);
  });

  it("shows a legend label that fits whole, in a bottom, a side and a wrapped legend", () => {
    // A line key's width plus a label's estimated width, less the key, is a
    // hair under the label's width in floating point: the label must not be
    // cut for that.
    const margin = seriesView("Margin", [3, 4]);
    expect(
      texts(
        render(chartView("line", [margin], { legend: "bottom" })),
        ".sheetwrite-chart-legend-item text",
      ),
    ).toEqual(["Margin"]);
    expect(
      texts(
        render(chartView("line", [margin], { legend: "right" })),
        ".sheetwrite-chart-legend-item text",
      ),
    ).toEqual(["Margin"]);
    const many = ["Margin", "Contribution margin", "Gross margin", "Net operating margin"].map(
      (name) => seriesView(name, [1, 2]),
    );
    const wrapped = render(chartView("line", many, { legend: "bottom" }));
    expect(texts(wrapped, ".sheetwrite-chart-legend-item text")).toContain("Net operating margin");
  });

  it("lists a bar chart's series bottom up and leaves out deleted entries", () => {
    expect(
      texts(render(chartView("bar", [NORTH, SOUTH])), ".sheetwrite-chart-legend-item text"),
    ).toEqual(["South", "North"]);
    const deleted = render(chartView("column", [NORTH, SOUTH], { deletedLegendEntries: [0] }));
    expect(texts(deleted, ".sheetwrite-chart-legend-item text")).toEqual(["South"]);
  });

  it("puts a Top Right legend at the top and lets an overlaid legend keep the plot's size", () => {
    const corner = render(chartView("column", [NORTH, SOUTH], { legend: "topRight" }));
    const right = render(chartView("column", [NORTH, SOUTH], { legend: "right" }));
    const first_y = (svg: Element) =>
      number_attribute(svg.querySelector(".sheetwrite-chart-legend-item text"), "y");
    expect(first_y(corner)).toBeLessThan(first_y(right));
    // The plot keeps the chart's width under a Top Right legend.
    expect(plot_right(corner)).toBeGreaterThan(plot_right(right));
    const overlaid = render(
      chartView("column", [NORTH, SOUTH], { legend: "right", legendOverlay: true }),
    );
    expect(plot_right(overlaid)).toBeGreaterThan(plot_right(right));
    expect(overlaid.lastElementChild?.getAttribute("class")).toBe("sheetwrite-chart-legend");
  });

  /**
   * Goal: a PivotChart's legend and title stay clear of the field buttons
   * the grid draws over its edges, as Excel lays them out. Method: render a
   * chart with a bottom legend and a title, with 40 px reserved at the
   * bottom and 30 px at the top, and compare each entry's and the title's
   * text box with those strips.
   */
  it("lays the legend and the title out clear of reserved edges", () => {
    const reserve = { top: 30, bottom: 40 };
    const view = chartView("column", [NORTH, SOUTH], { legend: "bottom", title: "Revenue" });
    const svg = renderChartSvg(view, SIZE, { reserve });
    const font_size = (node: Element) => number_attribute(node, "font-size");
    for (const text of svg.querySelectorAll(".sheetwrite-chart-legend-item text")) {
      expect(number_attribute(text, "y") + font_size(text) / 2).toBeLessThanOrEqual(
        SIZE.height - reserve.bottom,
      );
    }
    const title = svg.querySelector(".sheetwrite-chart-title");
    expect(title).not.toBeNull();
    if (title) expect(number_attribute(title, "y")).toBeGreaterThanOrEqual(reserve.top);
  });

  it("wraps a bottom legend that does not fit into equal columns", () => {
    const names = [
      "North America",
      "South America",
      "Western Europe",
      "Eastern Europe",
      "Asia Pacific",
      "Middle East and Africa",
    ];
    const series = names.map((name) => seriesView(name, [1, 2]));
    const svg = render(chartView("column", series, { legend: "bottom" }));
    const items = [...svg.querySelectorAll(".sheetwrite-chart-legend-item text")];
    const xs = [...new Set(items.map((item) => number_attribute(item, "x")))];
    const ys = [...new Set(items.map((item) => number_attribute(item, "y")))];
    expect(ys.length).toBeGreaterThan(1);
    // Entries in one column share their x, so there are fewer distinct xs than entries.
    expect(xs.length).toBeLessThan(items.length);
    expect(xs.length * ys.length).toBeGreaterThanOrEqual(items.length);
  });
});

// Excel 16.0.20625's bar charts, from `Chart.Export` pictures of charts it built.
describe("category order", () => {
  const NORTH = seriesView("North", [4, 6, 5, 8], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const SOUTH = seriesView("South", [3, 5, 7, 6], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const label_y = (svg: Element, text: string) =>
    number_attribute(
      [...svg.querySelectorAll(".sheetwrite-chart-category-axis text")].find(
        (node) => node.textContent === text,
      ),
      "y",
    );
  const bar_ys = (svg: Element, series: number) =>
    [...svg.querySelectorAll(".sheetwrite-chart-series")][series]?.querySelectorAll(
      ".sheetwrite-chart-bar",
    ) ?? [];

  it("puts a bar chart's first category next to the origin and its first series lowest", () => {
    const svg = render(chartView("bar", [NORTH, SOUTH]));
    expect(label_y(svg, "Q1")).toBeGreaterThan(label_y(svg, "Q4"));
    const north_q1 = number_attribute(bar_ys(svg, 0)[0], "y");
    const south_q1 = number_attribute(bar_ys(svg, 1)[0], "y");
    expect(north_q1).toBeGreaterThan(south_q1);
  });

  it("runs reversed categories from the top of a bar chart, with the value axis over the plot", () => {
    const svg = render(chartView("bar", [NORTH, SOUTH], { axes: { y: { reverse: true } } }));
    expect(label_y(svg, "Q1")).toBeLessThan(label_y(svg, "Q4"));
    const value_label = svg.querySelector(".sheetwrite-chart-value-axis text");
    expect(number_attribute(value_label, "y")).toBeLessThan(label_y(svg, "Q1"));
  });

  it("lists a reversed bar chart's legend top down, as its bars run", () => {
    const svg = render(chartView("bar", [NORTH, SOUTH], { axes: { y: { reverse: true } } }));
    expect(texts(svg, ".sheetwrite-chart-legend-item text")).toEqual(["North", "South"]);
  });

  it("runs reversed categories of a column chart from the right, with the value axis there", () => {
    const svg = render(chartView("column", [NORTH, SOUTH], { axes: { x: { reverse: true } } }));
    const label_x = (text: string) =>
      number_attribute(
        [...svg.querySelectorAll(".sheetwrite-chart-category-axis text")].find(
          (node) => node.textContent === text,
        ),
        "x",
      );
    expect(label_x("Q1")).toBeGreaterThan(label_x("Q4"));
    const value_label = svg.querySelector(".sheetwrite-chart-value-axis text");
    expect(value_label?.getAttribute("text-anchor")).toBe("start");
  });
});

// Excel 16.0.20625's lines and markers, from its `Chart.Export` pictures and its saved files.
describe("lines and markers", () => {
  const NORTH = seriesView("North", [4, 6, 5, 8], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const lines = (svg: Element) => [...svg.querySelectorAll(".sheetwrite-chart-line")];
  const chart_series = () => ({
    values: { sheet: "s", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } },
  });

  it("draws Excel's 2.25 pt line with round caps and joins", () => {
    const [line] = lines(render(chartView("line", [NORTH])));
    expect(line?.getAttribute("stroke-width")).toBe("3");
    expect([line?.getAttribute("stroke-linecap"), line?.getAttribute("stroke-linejoin")]).toEqual([
      "round",
      "round",
    ]);
  });

  it("draws a Smoothed line in curves and a Double line as two strokes", () => {
    const smooth = render(
      chartView("line", [NORTH], { series: [{ ...chart_series(), smooth: true }] }),
    );
    expect(lines(smooth)[0]?.getAttribute("d")).toContain("C");
    const double = render(
      chartView("line", [NORTH], {
        series: [{ ...chart_series(), line: { width: 6, compound: "double", cap: "flat" } }],
      }),
    );
    const strokes = lines(double);
    expect(strokes).toHaveLength(2);
    expect(strokes.map((stroke) => stroke.getAttribute("stroke-width"))).toEqual([
      "2.6666666666666665",
      "2.6666666666666665",
    ]);
    expect(strokes[0]?.getAttribute("stroke-linecap")).toBe("butt");
  });

  it("fills and outlines markers with their Fill and Border, and draws Dash as a bar", () => {
    const svg = render(
      chartView("line", [NORTH], {
        series: [
          {
            ...chart_series(),
            marker: {
              symbol: "dash",
              size: 12,
              fill: "#ffff00",
              line: { color: "#ff0000", width: 1.5 },
            },
          },
        ],
      }),
    );
    const markers = svg.querySelector(".sheetwrite-chart-markers");
    expect(markers?.getAttribute("fill")).toBe("#ffff00");
    expect([markers?.getAttribute("stroke"), markers?.getAttribute("stroke-width")]).toEqual([
      "#ff0000",
      "2",
    ]);
    expect(markers?.getAttribute("d")).toMatch(/^M[\d.]+ [\d.]+h16v4h-16Z/);
  });
});

// Excel 16.0.20625's axes, from its `Chart.Export` pictures and saved files.
describe("axes", () => {
  const QUARTERS = ["Q1", "Q2", "Q3", "Q4"];
  const NORTH = seriesView("North", [4, 6, 5, 8], { categories: QUARTERS });
  const value_labels = (svg: Element) => texts(svg, ".sheetwrite-chart-value-axis text");
  const category_texts = (svg: Element) => [
    ...svg.querySelectorAll(".sheetwrite-chart-category-axis text"),
  ];

  it("leaves 5% of the data's span past an automatic axis end, as Excel does", () => {
    expect(tickScale(0, 8, 10, true).max).toBe(9);
    expect(tickScale(1, 4, 10, true)).toMatchObject({ min: 0, max: 4.5 });
    expect(tickScale(-3, 6, 10, true).min).toBe(-4);
  });

  it("draws no labels on a deleted axis and keeps its gridlines", () => {
    const svg = render(
      chartView("column", [NORTH], { axes: { y: { hidden: true }, x: { hidden: true } } }),
    );
    expect(value_labels(svg)).toEqual([]);
    expect(category_texts(svg)).toHaveLength(0);
    expect(svg.querySelectorAll(".sheetwrite-chart-value-axis line").length).toBeGreaterThan(0);
  });

  it("puts an area chart's points on the tick marks, from edge to edge", () => {
    const svg = render(chartView("area", [NORTH]));
    const [first, , , last] = category_texts(svg);
    const plot = svg.querySelector(".sheetwrite-chart-baseline");
    expect(number_attribute(first, "x")).toBeLessThanOrEqual(
      number_attribute(plot, "x1") + text_half(first),
    );
    expect(number_attribute(last, "x")).toBeGreaterThanOrEqual(
      number_attribute(plot, "x2") - text_half(last),
    );
  });

  it("puts the category labels next to the zero line when values go negative", () => {
    const mixed = seriesView("North", [4, -2, 5, 3], { categories: QUARTERS });
    const svg = render(chartView("column", [mixed]));
    const baseline = number_attribute(svg.querySelector(".sheetwrite-chart-baseline"), "y1");
    const [label] = category_texts(svg);
    expect(number_attribute(label, "y")).toBeLessThan(baseline + 2 * 14);
    const bottom = Math.max(
      ...[...svg.querySelectorAll(".sheetwrite-chart-bar")].map(
        (bar) => number_attribute(bar, "y") + number_attribute(bar, "height"),
      ),
    );
    expect(number_attribute(label, "y")).toBeLessThan(bottom);
  });

  it("draws Gap Width 0 bars that touch", () => {
    const svg = render(chartView("column", [NORTH], { gapWidth: 0, overlap: 0 }));
    const [first, second] = [...svg.querySelectorAll(".sheetwrite-chart-bar")];
    expect(number_attribute(first, "x") + number_attribute(first, "width")).toBeCloseTo(
      number_attribute(second, "x"),
    );
  });

  it("places dates on a date axis by their date, a slot per day", () => {
    // 2 January 2026 and every second day after it.
    const dates = seriesView("Sales", [1, 2, 3], {
      categories: [46024, 46026, 46028],
      categoryFormats: ["m/d/yyyy", "m/d/yyyy", "m/d/yyyy"],
    });
    const svg = render(chartView("column", [dates]));
    const bars = [...svg.querySelectorAll(".sheetwrite-chart-bar")];
    const step = number_attribute(bars[1], "x") - number_attribute(bars[0], "x");
    const width = number_attribute(bars[0], "width");
    // Each bar fills part of a one-day slot, and the next date is two slots on.
    expect(step).toBeGreaterThan(2 * width);
    const text = render(chartView("column", [dates], { axes: { x: { type: "text" } } }));
    const even = [...text.querySelectorAll(".sheetwrite-chart-bar")];
    expect(number_attribute(even[1], "x") - number_attribute(even[0], "x")).toBeLessThan(step);
  });
});

// Excel 16.0.20625's Stacked and 100% Stacked types (`c:grouping`), from its pictures.
describe("stacked types", () => {
  const NORTH = seriesView("North", [4, 6, 5, 8], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const SOUTH = seriesView("South", [3, 5, 7, 6], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const bars_of = (svg: Element, series: number) =>
    [...(svg.querySelectorAll(".sheetwrite-chart-series")[series]?.children ?? [])].filter(
      (node) => node.getAttribute("class") === "sheetwrite-chart-bar",
    );

  it("stacks each series's columns on the last's, in one column per category", () => {
    const svg = render(chartView("column", [NORTH, SOUTH], { grouping: "stacked" }));
    const [north, south] = [bars_of(svg, 0), bars_of(svg, 1)];
    expect(south).toHaveLength(4);
    south.forEach((bar, index) => {
      expect(number_attribute(bar, "x")).toBe(number_attribute(north[index], "x"));
      expect(number_attribute(bar, "y") + number_attribute(bar, "height")).toBeCloseTo(
        number_attribute(north[index], "y"),
      );
    });
    // Q4's stack of 14 is the tallest: the axis runs to 16, as in Excel.
    expect(texts(svg, ".sheetwrite-chart-value-axis text").at(-1)).toBe("16");
  });

  it("runs every 100% stack to the top of an axis from 0% to 100%", () => {
    const svg = render(chartView("column", [NORTH, SOUTH], { grouping: "percentStacked" }));
    const labels = texts(svg, ".sheetwrite-chart-value-axis text");
    expect([labels[0], labels.at(-1)]).toEqual(["0%", "100%"]);
    const tops = bars_of(svg, 1).map((bar) => number_attribute(bar, "y"));
    for (const top of tops) expect(top).toBeCloseTo(tops[0] ?? 0);

    // With negative values, the bars stack below zero and the minimum stays automatic.
    const negative = seriesView("South", [-3, 5, -1, 6]);
    const mixed = texts(
      render(chartView("column", [NORTH, negative], { grouping: "percentStacked" })),
      ".sheetwrite-chart-value-axis text",
    );
    expect(mixed[0]?.startsWith("-")).toBe(true);
    expect(mixed.at(-1)).toBe("100%");
  });

  // Excel 16.0.20625's automatic major unit for Insert › Chart's charts (a
  // title and a bottom legend) of these sizes: steps of 1, 2 or 5, ticks far
  // enough apart, and at most 10 steps.
  it.each([
    ["bar", "percentStacked", 480, 288, ["0%", "20%", "40%", "60%", "80%", "100%"]],
    [
      "bar",
      "percentStacked",
      520,
      288,
      ["0%", "10%", "20%", "30%", "40%", "50%", "60%", "70%", "80%", "90%", "100%"],
    ],
    ["bar", "stacked", 360, 288, ["0", "5", "10", "15"]],
    ["column", "stacked", 480, 400, ["0", "2", "4", "6", "8", "10", "12", "14", "16"]],
  ] as const)(
    "steps a %s %s axis at %i×%i as Excel does",
    (kind, grouping, width, height, expected) => {
      const view = chartView(kind, [NORTH, SOUTH], {
        grouping,
        title: "Chart Title",
        legend: "bottom",
      });
      const svg = renderChartSvg(view, { width, height });
      expect(texts(svg, ".sheetwrite-chart-value-axis text")).toEqual([...expected]);
    },
  );

  it("closes a stacked area along the area under it and centers its labels in it", () => {
    const svg = render(
      chartView("area", [NORTH, SOUTH], { grouping: "stacked", dataLabels: { value: true } }),
    );
    const areas = [...svg.querySelectorAll(".sheetwrite-chart-area")];
    const lower = path_points(areas[0]?.getAttribute("d")).slice(0, 4);
    const upper = path_points(areas[1]?.getAttribute("d"));
    // The upper area runs along its tops, then back along the lower area's tops.
    expect(upper.slice(4).toReversed()).toEqual(lower);
    const [north_labels] = [...svg.querySelectorAll(".sheetwrite-chart-data-labels")];
    const label_y = number_attribute(north_labels?.querySelector("text"), "y");
    const zero = Math.max(...path_points(areas[0]?.getAttribute("d")).map(([, y]) => y));
    expect(label_y).toBeCloseTo(((lower[0]?.[1] ?? 0) + zero) / 2);
  });

  it("draws a stacked line at the running total", () => {
    const svg = render(chartView("line", [NORTH, SOUTH], { grouping: "stacked" }));
    const lines = [...svg.querySelectorAll(".sheetwrite-chart-series path")];
    const [north, south] = lines.map((line) => path_points(line.getAttribute("d")));
    const plain = render(chartView("line", [NORTH, SOUTH]));
    // South's first point is at 4 + 3 = 7, above North's 4.
    expect(south?.[0]?.[1]).toBeLessThan(north?.[0]?.[1] ?? 0);
    expect(texts(svg, ".sheetwrite-chart-value-axis text").at(-1)).toBe("16");
    expect(texts(plain, ".sheetwrite-chart-value-axis text").at(-1)).toBe("9");
  });

  // A stacked column's side legend lists South over North; a stacked bar's runs left to right.
  it("lists a side legend top down from the last series, as the columns stack", () => {
    const legend = (kind: ChartKind, position: "right" | "left" | "bottom") =>
      texts(
        render(chartView(kind, [NORTH, SOUTH], { grouping: "stacked", legend: position })),
        ".sheetwrite-chart-legend-item text",
      );
    expect(legend("column", "right")).toEqual(["South", "North"]);
    expect(legend("area", "left")).toEqual(["South", "North"]);
    expect(legend("column", "bottom")).toEqual(["North", "South"]);
    expect(legend("bar", "right")).toEqual(["North", "South"]);
    expect(legend("bar", "bottom")).toEqual(["North", "South"]);
  });
});

// Excel 16.0.20625's Clustered Column - Line on Secondary Axis, from its pictures.
describe("combo charts", () => {
  const NORTH = seriesView("North", [4, 6, 5, 8], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const SOUTH = seriesView("South", [30, 50, 75, 60], { categories: ["Q1", "Q2", "Q3", "Q4"] });
  const values = { sheet: "s", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } };
  const combo = (second: Partial<ChartView["chart"]["series"][number]>) =>
    render(
      chartView("column", [NORTH, SOUTH], {
        series: [{ values }, { values, kind: "line", ...second }],
      }),
    );

  it("draws a series as its own kind against a secondary axis at the right", () => {
    const svg = combo({ secondaryAxis: true });
    expect(svg.querySelectorAll(".sheetwrite-chart-bar")).toHaveLength(4);
    const [primary, secondary] = [...svg.querySelectorAll(".sheetwrite-chart-value-axis")];
    // South's 75 reads on its own axis, to 80, as Excel's does; North's 8 on the primary, to 9.
    expect([...(primary?.querySelectorAll("text") ?? [])].at(-1)?.textContent).toBe("9");
    expect([...(secondary?.querySelectorAll("text") ?? [])].at(-1)?.textContent).toBe("80");
    // The secondary axis has no gridlines, and its labels are right of the plot.
    expect(secondary?.querySelectorAll("line")).toHaveLength(0);
    const bars = [...svg.querySelectorAll(".sheetwrite-chart-bar")];
    const plot_right = Math.max(
      ...bars.map((bar) => number_attribute(bar, "x") + number_attribute(bar, "width")),
    );
    for (const label of secondary?.querySelectorAll("text") ?? []) {
      expect(number_attribute(label, "x")).toBeGreaterThan(plot_right);
    }
    // The line's highest point, 75 of 80, is above the tallest column, 8 of 9.
    const line = path_points(svg.querySelector(".sheetwrite-chart-series path")?.getAttribute("d"));
    const top = Math.min(...bars.map((bar) => number_attribute(bar, "y")));
    expect(Math.min(...line.map(([, y]) => y))).toBeLessThan(top);
    // Each legend key follows its series's kind: a square, then a line.
    const keys = [...svg.querySelectorAll(".sheetwrite-chart-legend-key")];
    expect(keys.map((key) => key.tagName.toLowerCase())).toEqual(["rect", "path"]);

    // Excel 16.0.20625 plots the secondary series on the primary axis once the secondary
    // vertical axis is deleted, and the primary axis then spans their values.
    const deleted = render(
      chartView("column", [NORTH, SOUTH], {
        series: [{ values }, { values, kind: "line", secondaryAxis: true }],
        axes: { y2: { hidden: true } },
      }),
    );
    expect(deleted.querySelectorAll(".sheetwrite-chart-value-axis")).toHaveLength(1);
    expect(texts(deleted, ".sheetwrite-chart-value-axis text").at(-1)).toBe("80");
  });

  it("draws a combo on one axis with its columns in the band and its line on their centers", () => {
    const svg = combo({});
    expect(svg.querySelectorAll(".sheetwrite-chart-value-axis")).toHaveLength(1);
    const bars = [...svg.querySelectorAll(".sheetwrite-chart-bar")];
    const line = path_points(svg.querySelector(".sheetwrite-chart-series path")?.getAttribute("d"));
    bars.forEach((bar, index) => {
      const center = number_attribute(bar, "x") + number_attribute(bar, "width") / 2;
      expect(line[index]?.[0]).toBeCloseTo(center);
    });
  });

  // Excel's Format Axis on the secondary vertical axis: its own bounds, number format and
  // title; Chart Elements › Axes › Secondary Horizontal puts the categories over the plot.
  it("draws the secondary axes with their own format and title", () => {
    const share = seriesView("Share", [0.12, 0.18, 0.15, 0.25], {
      categories: ["Q1", "Q2", "Q3", "Q4"],
    });
    const svg = render(
      chartView("column", [NORTH, share], {
        series: [{ values }, { values, kind: "line", secondaryAxis: true }],
        axes: { y2: { max: 0.5, numberFormat: "0%" }, y2Title: "Share", x2: { hidden: false } },
      }),
    );
    const secondary = [...svg.querySelectorAll(".sheetwrite-chart-value-axis")][1];
    const labels = [...(secondary?.querySelectorAll("text") ?? [])].map((node) => node.textContent);
    expect([labels[0], labels.at(-1)]).toEqual(["0%", "50%"]);
    const title = svg.querySelector('.sheetwrite-chart-axis-title[data-axis="y2"]');
    expect(title?.textContent).toBe("Share");
    expect(number_attribute(title, "x")).toBeGreaterThan(
      Math.max(
        ...[...(secondary?.querySelectorAll("text") ?? [])].map((node) =>
          number_attribute(node, "x"),
        ),
      ),
    );
    const top = Math.min(
      ...[...svg.querySelectorAll(".sheetwrite-chart-bar")].map((bar) =>
        number_attribute(bar, "y"),
      ),
    );
    const category_rows = [...svg.querySelectorAll(".sheetwrite-chart-category-axis")].map(
      (group) => number_attribute(group.querySelector("text"), "y"),
    );
    expect(category_rows.some((y) => y < top)).toBe(true);
  });

  // Excel 16.0.20625 draws, lists and saves a combo chart's plots areas first, then columns,
  // then lines, whichever axis each is on.
  it("draws and lists the plots areas first, then columns, then lines", () => {
    const share = seriesView("Share", [3, 4, 2, 5], { categories: ["Q1", "Q2", "Q3", "Q4"] });
    const svg = render(
      chartView("line", [NORTH, SOUTH, share], {
        legend: "right",
        series: [
          { values },
          { values, kind: "column" },
          { values, kind: "area", secondaryAxis: true },
        ],
      }),
    );
    const groups = [...svg.querySelectorAll(".sheetwrite-chart-series")];
    expect(groups[0]?.querySelector(".sheetwrite-chart-area")).not.toBeNull();
    expect(groups[1]?.querySelector(".sheetwrite-chart-bar")).not.toBeNull();
    expect(texts(svg, ".sheetwrite-chart-legend text")).toEqual(["Share", "South", "North"]);

    // A stacked plot lists its series bottom up in a legend at the side, as they stack.
    const stacked = render(
      chartView("column", [NORTH, SOUTH, share], {
        legend: "right",
        series: [
          { values },
          { values, kind: "line", grouping: "stacked" },
          { values, kind: "line", grouping: "stacked" },
        ],
      }),
    );
    expect(texts(stacked, ".sheetwrite-chart-legend text")).toEqual(["North", "Share", "South"]);
  });

  // Excel's Stacked Area - Clustered Column: the areas stack, the columns do not.
  it("stacks a Stacked plot of a combo chart and leaves its other plots", () => {
    const svg = render(
      chartView(
        "area",
        [NORTH, seriesView("South", [3, 5, 7, 6]), seriesView("East", [2, 9, 3, 4])],
        {
          grouping: "stacked",
          series: [{ values }, { values }, { values, kind: "column" }],
        },
      ),
    );
    // Q4's stack of 14 sets the axis, to 16; East's columns stand alone on zero.
    expect(texts(svg, ".sheetwrite-chart-value-axis text").at(-1)).toBe("16");
    const bars = [...svg.querySelectorAll(".sheetwrite-chart-bar")];
    expect(bars).toHaveLength(4);
    const zero = Math.max(
      ...bars.map((bar) => number_attribute(bar, "y") + number_attribute(bar, "height")),
    );
    for (const bar of bars) {
      expect(number_attribute(bar, "y") + number_attribute(bar, "height")).toBeCloseTo(zero);
    }
  });
});

// Excel 16.0.20625's Radar, Radar with Markers and Filled Radar, from its pictures.
describe("radar charts", () => {
  const CATEGORIES = ["Speed", "Power", "Range", "Cost", "Comfort", "Safety"];
  const NORTH = seriesView("North", [4, 6, 5, 8, 3, 7], { categories: CATEGORIES });
  const SOUTH = seriesView("South", [3, 5, 7, 6, 4, 5], { categories: CATEGORIES });
  // Insert › Chart's radar: a title, the legend at the top, 480×288 pt.
  const INSERTED = { width: 640, height: 384 };
  const radar = (fields: Partial<ChartDefinition> = {}, size = INSERTED) =>
    renderChartSvg(
      chartView("radar", [NORTH, SOUTH], { title: "Chart Title", legend: "top", ...fields }),
      size,
    );
  const label = (svg: Element, text: string) =>
    [...svg.querySelectorAll(".sheetwrite-chart-category-axis text")].find(
      (node) => node.textContent === text,
    );
  const rings = (svg: Element) =>
    (svg.querySelector(".sheetwrite-chart-radar-grid path")?.getAttribute("d") ?? "").split("Z")
      .length - 1;

  it("draws a polygon per tick, the categories clockwise from the top and the axis to the data", () => {
    const svg = radar();
    // The axis ends at the data's maximum of 8, without the headroom of other kinds.
    expect(texts(svg, ".sheetwrite-chart-value-axis text")).toEqual([
      "0",
      "1",
      "2",
      "3",
      "4",
      "5",
      "6",
      "7",
      "8",
    ]);
    expect(rings(svg)).toBe(8);
    const [speed, power, safety] = ["Speed", "Power", "Safety"].map((name) => label(svg, name));
    const center = number_attribute(speed, "x");
    expect(number_attribute(power, "x")).toBeGreaterThan(center);
    expect(number_attribute(safety, "x")).toBeLessThan(center);
    expect(number_attribute(speed, "y")).toBeLessThan(number_attribute(power, "y"));
    // Each series is a closed line through its six points; a plain radar draws no markers.
    const line = path_points(svg.querySelector(".sheetwrite-chart-series path")?.getAttribute("d"));
    expect(line).toHaveLength(7);
    expect(line[6]).toEqual(line[0] as [number, number]);
    expect(svg.querySelectorAll(".sheetwrite-chart-marker")).toHaveLength(0);
    // Its legend keys are lines.
    const keys = [...svg.querySelectorAll(".sheetwrite-chart-legend-key")];
    expect(keys.map((key) => key.tagName.toLowerCase())).toEqual(["path", "path"]);
  });

  it("fills a Filled Radar's shapes in order, keyed by squares, under the value labels", () => {
    const svg = radar({ radarFilled: true });
    const shapes = [...svg.querySelectorAll(".sheetwrite-chart-area")];
    expect(shapes).toHaveLength(2);
    const keys = [...svg.querySelectorAll(".sheetwrite-chart-legend-key")];
    expect(keys.map((key) => key.tagName.toLowerCase())).toEqual(["rect", "rect"]);
    const axis = svg.querySelector(".sheetwrite-chart-value-axis");
    // DOCUMENT_POSITION_FOLLOWING: the labels come after, so over, the last shape.
    expect((shapes[1]?.compareDocumentPosition(axis as Node) ?? 0) & 4).toBe(4);
  });

  // Excel 16.0.20625's major unit for a maximum of 8 on Insert › Chart's
  // radar at these sizes in points: by 5 on the smallest, by 2 on a radius
  // up to about 110 px, else by 1, never by 0.5.
  it.each([
    [240, 144, ["0", "5", "10"]],
    [420, 252, ["0", "2", "4", "6", "8"]],
    [480, 288, ["0", "1", "2", "3", "4", "5", "6", "7", "8"]],
    [960, 576, ["0", "1", "2", "3", "4", "5", "6", "7", "8"]],
  ] as const)("steps a radar of %i×%i pt as Excel does", (width, height, expected) => {
    const svg = radar({}, { width: (width * 4) / 3, height: (height * 4) / 3 });
    expect(texts(svg, ".sheetwrite-chart-value-axis text")).toEqual([...expected]);
  });

  it("follows the axes' formats as Excel draws them on a radar", () => {
    // Categories in reverse order run anticlockwise.
    const reversed = radar({ axes: { x: { reverse: true } } });
    expect(number_attribute(label(reversed, "Power"), "x")).toBeLessThan(
      number_attribute(label(reversed, "Speed"), "x"),
    );
    // A major unit of 3 takes the axis to 9, the first multiple past the data.
    expect(
      texts(radar({ axes: { y: { majorUnit: 3 } } }), ".sheetwrite-chart-value-axis text"),
    ).toEqual(["0", "3", "6", "9"]);
    // A deleted value axis, or its labels at None, keeps the polygons.
    for (const y of [{ hidden: true }, { labelPosition: "none" as const }]) {
      const svg = radar({ axes: { y } });
      expect(svg.querySelectorAll(".sheetwrite-chart-value-axis")).toHaveLength(0);
      expect(rings(svg)).toBe(8);
    }
    // A deleted category axis keeps the web without its labels.
    const unlabelled = radar({ axes: { x: { hidden: true } } });
    expect(unlabelled.querySelectorAll(".sheetwrite-chart-category-axis")).toHaveLength(0);
    expect(rings(unlabelled)).toBe(8);
    // Without major gridlines there are no polygons; minor ones draw between the ticks.
    expect(rings(radar({ axes: { y: { majorGridlines: false } } }))).toBe(0);
    expect(
      radar({ axes: { y: { minorGridlines: true } } }).querySelector(
        ".sheetwrite-chart-minor-gridlines",
      ),
    ).not.toBeNull();
  });
});

function text_half(node: Element | undefined): number {
  return ((node?.textContent ?? "").length * 12 * 0.6) / 2;
}
