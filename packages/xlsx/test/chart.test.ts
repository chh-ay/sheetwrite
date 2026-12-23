import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import {
  type ChartDefinition,
  type ChartKind,
  type ChartLabelPosition,
  type ChartSeries,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { isChartLiteral } from "@sheetwrite/core/codec";

import { drawnLine, drawnMarker } from "../src/chart-format-xml.js";
import { xlsxAddon } from "../src/index.js";
import { packageProblems } from "./raw-opc.js";
import {
  book,
  collectWarnings,
  columns,
  editParts,
  fixture,
  partNames,
  partText,
  range,
  sheet,
  sheetAt,
  sheetNamed,
  withoutSidecar,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const KINDS: ChartKind[] = ["column", "bar", "line", "area", "pie", "doughnut", "scatter"];
const DRAWING = "xl/drawings/sheetwrite-drawing1.xml";
const drawing_count = (bytes: Uint8Array) =>
  partText(bytes, "xl/worksheets/sheet1.xml").match(/<drawing\b/g)?.length ?? 0;
/** A label position each kind takes; doughnut and area charts take none. */
const LABEL_POSITIONS: Partial<Record<ChartKind, ChartLabelPosition>> = {
  column: "insideEnd",
  bar: "outsideEnd",
  line: "above",
  pie: "bestFit",
  scatter: "right",
};

/** Every format a chart of `kind` can hold, with palettes that alternate by chart. */
function chart_format(kind: ChartKind, index: number): Partial<ChartDefinition> {
  const round = kind === "pie" || kind === "doughnut";
  const position = LABEL_POSITIONS[kind];
  const category = { majorGridlines: true, numberFormat: "@" };
  const value = {
    min: 0,
    max: 10,
    majorUnit: 2.5,
    numberFormat: "0.0",
    majorGridlines: false,
    minorGridlines: true,
  };
  return {
    colors: index % 2 === 0 ? "monochromatic9" : "colorful3",
    // Office's chart style IDs, kept as they are whatever they draw.
    style: 201 + index,
    legacyStyle: index + 1,
    chartArea: { fill: "#fafafa", line: { color: "accent2", width: 0.75, dash: "dash" } },
    plotArea: { fill: "none" },
    dataLabels: {
      value: true,
      ...(round ? { percent: true } : {}),
      ...(position === undefined ? {} : { position }),
      numberFormat: "0.0",
    },
    ...(round
      ? {}
      : {
          axes: {
            xTitle: "Quarter",
            yTitle: "Revenue",
            ...(kind === "bar" ? { x: value, y: category } : { x: category, y: value }),
          },
        }),
    // The kinds Excel draws a data table for: one with keys, one without its outline.
    ...(kind === "column" || kind === "line" ? { dataTable: { legendKeys: true } } : {}),
    ...(kind === "bar" || kind === "area" ? { dataTable: { outline: false } } : {}),
  };
}

/** The format of a chart's first series. */
function series_format(kind: ChartKind): Partial<ChartSeries> {
  const line = kind === "line" || kind === "scatter";
  return {
    ...(line ? { marker: { symbol: "diamond", size: 7 } } : { fill: "#1f6fd1" }),
    line: { color: "#c2410c", width: 2.25, dash: "roundDot" },
    dataLabels: { category: true, seriesName: true },
  };
}

function authored(): WorkbookSnapshot {
  return book([
    sheet(
      "data",
      "O'Brien sales",
      [
        ["Sales", null, null],
        [1, 2, 3],
        [2, 3, 4],
      ],
      {
        rowCount: 20,
        columns: columns(10, "number"),
        charts: KINDS.map((kind, index): ChartDefinition => ({
          id: `chart-${kind}`,
          kind,
          title: `${kind} & sales`,
          ...chart_format(kind, index),
          legend: "bottom",
          anchor: { row: index, col: 4, offsetX: 2, offsetY: 3, width: 420, height: 280 },
          series: [
            {
              nameRange: range("data", 0, 0),
              values: range("data", 1, 1, 2, 1),
              categories: range("data", 1, 0, 2, 0),
              ...series_format(kind),
            },
            { name: "Other", values: range("data", 1, 2, 2, 2) },
          ],
        })),
      },
    ),
  ]);
}

/**
 * `snapshot` as a file without the sidecar reads: each line and scatter
 * series carries the line and marker it draws, which the writer writes so
 * that Excel draws them too.
 */
function as_written(snapshot: WorkbookSnapshot): WorkbookSnapshot {
  return {
    ...snapshot,
    sheets: snapshot.sheets.map((entry) => ({
      ...entry,
      charts: entry.charts?.map((chart) =>
        chart.kind === "line" || chart.kind === "scatter"
          ? {
              ...chart,
              series: chart.series.map((series) => ({
                ...series,
                line: drawnLine(chart.kind, series.line),
                marker: drawnMarker(chart.kind, series.marker),
              })),
            }
          : chart,
      ),
    })),
  };
}

/** Without the sidecar the sheet gets a new ID, so compare ranges by sheet name instead. */
function portable(snapshot: WorkbookSnapshot, sheet_name: string): unknown {
  const names = new Map(snapshot.sheets.map((entry) => [entry.id, entry.name]));
  const reference = (target: ChartDefinition["series"][number]["values"] | undefined) =>
    target && target !== "#REF!" && !isChartLiteral(target)
      ? { ...target, sheet: names.get(target.sheet) }
      : target;
  return sheetNamed(snapshot, sheet_name).charts?.map((chart) => ({
    ...chart,
    id: undefined,
    series: chart.series.map((series) => ({
      ...series,
      values: reference(series.values),
      ...(series.categories === undefined ? {} : { categories: reference(series.categories) }),
      ...(series.nameRange === undefined ? {} : { nameRange: reference(series.nameRange) }),
    })),
  }));
}

describe("native XLSX charts", () => {
  it("round trips all seven kinds, ranges, titles, axes, legends, formats and anchors from DrawingML alone", async () => {
    const snapshot = authored();
    const bytes = await toXlsxWorkbook(snapshot);
    const restored = await fromXlsxWorkbook(withoutSidecar(bytes));

    expect(portable(restored, "O'Brien sales")).toEqual(
      portable(as_written(snapshot), "O'Brien sales"),
    );
    expect(packageProblems(bytes)).toEqual([]);
    const parts = partNames(bytes);
    expect(parts.filter((part) => /^xl\/charts\/[^/]*chart[^/]*\.xml$/.test(part))).toHaveLength(
      KINDS.length,
    );
    // Each chart has a palette, so each has a Chart Colors part.
    expect(parts.filter((part) => /^xl\/charts\/[^/]*colors[^/]*\.xml$/.test(part))).toHaveLength(
      KINDS.length,
    );
    expect(drawing_count(bytes)).toBe(1);
  });

  it("keeps chart IDs, an omitted legend and subpixel anchors through the sidecar", async () => {
    const snapshot = authored();
    const [first] = sheetAt(snapshot).charts ?? [];
    if (!first) throw new Error("authored workbook has no chart");
    delete first.legend;
    first.anchor = { ...first.anchor, offsetX: 2.25, width: 420.5 };

    const restored = await fromXlsxWorkbook(await toXlsxWorkbook(snapshot));

    expect(sheetAt(restored).charts).toEqual(sheetAt(snapshot).charts);
  });

  // Excel 16.0.20625 reads each of these elements' absence its own way: on
  // opening a file without them it rounds the corners, smooths line and
  // scatter series, gives them its automatic markers and a 3 pt line, draws a
  // scatter line, inverts negative bars and lays bars out at gap width 150.
  it("writes the corners, smoothing, markers, lines and bar layout Sheetwrite draws", async () => {
    const bytes = await toXlsxWorkbook(authored());
    const chart = (kind: ChartKind) =>
      partText(bytes, `xl/charts/sheetwrite-chart1-${KINDS.indexOf(kind) + 1}.xml`);
    const series = (kind: ChartKind) => chart(kind).split("<c:ser>").slice(1);

    for (const kind of KINDS) expect(chart(kind)).toContain('<c:roundedCorners val="0"/>');
    for (const kind of ["line", "scatter"] as const) {
      for (const entry of series(kind)) expect(entry).toContain('<c:smooth val="0"/></c:ser>');
    }
    const [, line_other = ""] = series("line");
    expect(line_other).toContain('<a:ln w="28575" cap="rnd">');
    expect(line_other).toContain("<a:round/></a:ln>");
    expect(line_other).toContain('<c:marker><c:symbol val="none"/></c:marker>');
    expect(chart("line")).toContain('<c:marker val="1"/><c:axId');
    const [, scatter_other = ""] = series("scatter");
    expect(scatter_other).toContain("<a:noFill/></a:ln>");
    expect(scatter_other).toContain('<c:marker><c:symbol val="circle"/><c:size val="5"/>');
    for (const kind of ["column", "bar"] as const) {
      for (const entry of series(kind)) expect(entry).toContain('<c:invertIfNegative val="0"/>');
      expect(chart(kind)).toContain('<c:gapWidth val="219"/><c:overlap val="-27"/>');
    }
  });

  // Excel 16.0.20625 draws a chart file without `c:txPr` and `c:spPr` in black 10 pt text with
  // black gridlines and no border; its own save writes the grey text, lines and border.
  it("writes Excel's chart text, lines and border, and reads them back as defaults", async () => {
    const snapshot = authored();
    const [first] = sheetAt(snapshot).charts ?? [];
    if (!first) throw new Error("authored workbook has no chart");
    delete first.chartArea;
    const bytes = await toXlsxWorkbook(snapshot);
    const column = partText(bytes, "xl/charts/sheetwrite-chart1-1.xml");
    const grey_text =
      '<a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill>';
    const grey_line =
      '<a:ln w="9525"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill></a:ln>';

    expect(column).toContain(`<a:defRPr sz="1400" b="0" i="0">${grey_text}</a:defRPr>`);
    expect(column).toContain(
      `<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0">${grey_text}`,
    );
    expect(column).toContain(`<c:majorGridlines><c:spPr>${grey_line}</c:spPr></c:majorGridlines>`);
    expect(column).toContain(
      `</c:chart><c:spPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill>${grey_line}</c:spPr>`,
    );
    const [restored] = sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    expect(restored?.text).toBeUndefined();
    expect(restored?.titleText).toBeUndefined();
    expect(restored?.legendText).toBeUndefined();
    expect(restored?.chartArea).toBeUndefined();
  });

  // Excel 16.0.20625 saves Home › Font on a chart element as that element's `c:txPr`.
  it("round trips the fonts of the chart, its title, axes, legend and data labels", async () => {
    const snapshot = authored();
    const [column] = sheetAt(snapshot).charts ?? [];
    if (!column) throw new Error("authored workbook has no column chart");
    Object.assign(column, {
      text: { size: 12 },
      titleText: { size: 20, bold: true },
      legendText: { italic: true },
      dataLabels: { value: true, text: { color: "accent2" } },
      axes: { ...column.axes, y: { ...column.axes?.y, text: { color: "#ff0000", size: 10 } } },
    });

    const bytes = await toXlsxWorkbook(snapshot);
    const [restored] = sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    expect(restored).toMatchObject({
      text: { size: 12 },
      titleText: { size: 20, bold: true },
      legendText: { italic: true },
      dataLabels: { value: true, text: { color: "accent2" } },
      axes: { y: { text: { color: "#ff0000", size: 10 } } },
    });
    expect(restored?.axes?.x?.text).toBeUndefined();
  });

  // Excel 16.0.20625 saves a new doughnut with `c:holeSize val="75"` and Doughnut Hole Size as it.
  it("round trips Doughnut Hole Size, writing Excel's 75% when the chart has none", async () => {
    const snapshot = authored();
    const doughnut = (sheetAt(snapshot).charts ?? []).find((chart) => chart.kind === "doughnut");
    if (!doughnut) throw new Error("authored workbook has no doughnut");
    const index = KINDS.indexOf("doughnut") + 1;

    const automatic = await toXlsxWorkbook(snapshot);
    expect(partText(automatic, `xl/charts/sheetwrite-chart1-${index}.xml`)).toContain(
      '<c:holeSize val="75"/>',
    );
    doughnut.holeSize = 50;
    const bytes = await toXlsxWorkbook(snapshot);
    expect(partText(bytes, `xl/charts/sheetwrite-chart1-${index}.xml`)).toContain(
      '<c:holeSize val="50"/>',
    );
    const restored = (sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? []).find(
      (chart) => chart.kind === "doughnut",
    );
    expect(restored?.holeSize).toBe(50);
  });

  // Excel 16.0.20625 saves each slice of a new pie or doughnut with a 1.5 pt Background 1
  // border; without it, Excel draws our slices with a hairline between them.
  it("writes Excel's slice border unless the series sets its own line", async () => {
    const snapshot = authored();
    const doughnut = (sheetAt(snapshot).charts ?? []).find((chart) => chart.kind === "doughnut");
    if (!doughnut) throw new Error("authored workbook has no doughnut");
    const part = `xl/charts/sheetwrite-chart1-${KINDS.indexOf("doughnut") + 1}.xml`;
    const border = '<a:ln w="19050"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln>';

    expect(partText(await toXlsxWorkbook(snapshot), part)).toContain(border);
    doughnut.series = doughnut.series.map((series) => ({ ...series, line: { color: "#000000" } }));
    expect(partText(await toXlsxWorkbook(snapshot), part)).not.toContain(border);
  });

  // Excel 16.0.20625 saves a Stacked Column with `c:grouping val="stacked"`, gap width 150 and
  // overlap 100, and lists a stacked chart's side legend from the last series down.
  it("round trips Stacked and 100% Stacked types with Excel's gap, overlap and legend order", async () => {
    const snapshot = authored();
    const charts = sheetAt(snapshot).charts ?? [];
    const column = charts.find((chart) => chart.kind === "column");
    const area = charts.find((chart) => chart.kind === "area");
    if (!column || !area) throw new Error("authored workbook has no column or area chart");
    delete column.gapWidth;
    delete column.overlap;
    column.grouping = "stacked";
    column.legend = "right";
    column.deletedLegendEntries = [0];
    area.grouping = "percentStacked";
    const part = (kind: ChartKind) => `xl/charts/sheetwrite-chart1-${KINDS.indexOf(kind) + 1}.xml`;

    const bytes = await toXlsxWorkbook(snapshot);
    const column_xml = partText(bytes, part("column"));
    expect(column_xml).toContain('<c:grouping val="stacked"/>');
    expect(column_xml).toContain('<c:gapWidth val="150"/><c:overlap val="100"/>');
    // The first series is the legend's last entry.
    expect(column_xml).toContain(`<c:legendEntry><c:idx val="${column.series.length - 1}"/>`);
    expect(partText(bytes, part("area"))).toContain('<c:grouping val="percentStacked"/>');

    const restored = sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    const read_column = restored.find((chart) => chart.kind === "column");
    expect(read_column?.grouping).toBe("stacked");
    expect(read_column).not.toHaveProperty("gapWidth");
    expect(read_column).not.toHaveProperty("overlap");
    expect(read_column?.deletedLegendEntries).toEqual([0]);
    expect(restored.find((chart) => chart.kind === "area")?.grouping).toBe("percentStacked");
    expect(restored.find((chart) => chart.kind === "line")).not.toHaveProperty("grouping");
  });

  // Excel 16.0.20625 saves a combo chart as a plot per kind and axis, areas first, then
  // columns, then lines, whatever their axis. The secondary plots read a second pair of
  // axes: a value axis at the right that crosses at the maximum, and a category axis that
  // is deleted until Secondary Horizontal is checked, then over the plot.
  it("round trips combo charts as Excel's plots and secondary axes", async () => {
    const snapshot = authored();
    const charts = sheetAt(snapshot).charts ?? [];
    const of_kind = (kind: ChartKind) => {
      const chart = charts.find((entry) => entry.kind === kind);
      if (!chart) throw new Error(`authored workbook has no ${kind} chart`);
      return chart;
    };
    const with_second = (chart: ChartDefinition, second: Partial<ChartSeries>) => {
      chart.series = chart.series.map((series, index) =>
        index === 1 ? { ...series, ...second } : series,
      );
    };
    // Clustered Column - Line on Secondary Axis, its secondary axes formatted and titled.
    const column = of_kind("column");
    with_second(column, { kind: "line", secondaryAxis: true });
    column.axes = {
      ...column.axes,
      y2: { max: 0.5, numberFormat: "0%", majorGridlines: true },
      y2Title: "Share",
      x2: { hidden: false },
      x2Title: "Period",
    };
    // Stacked Area - Clustered Column.
    const area = of_kind("area");
    area.grouping = "stacked";
    with_second(area, { kind: "column" });
    // A line chart whose secondary plot, an area, Excel saves and lists first, so its line's
    // deleted legend entry is the second.
    const line = of_kind("line");
    with_second(line, { kind: "area", grouping: "stacked", secondaryAxis: true });
    line.deletedLegendEntries = [0];
    const part = (kind: ChartKind) => `xl/charts/sheetwrite-chart1-${KINDS.indexOf(kind) + 1}.xml`;

    const bytes = await toXlsxWorkbook(snapshot);
    expect(partText(bytes, part("column"))).toMatch(
      /<c:barChart>.*<c:axId val="1"\/><c:axId val="2"\/><\/c:barChart><c:lineChart>.*<c:axId val="3"\/><c:axId val="4"\/><\/c:lineChart>.*<c:valAx><c:axId val="4"\/>.*?<c:axPos val="r"\/>.*?<c:crosses val="max"\/>.*?<\/c:valAx><c:catAx><c:axId val="3"\/>.*?<c:delete val="0"\/><c:axPos val="t"\/>/,
    );
    expect(partText(bytes, part("area"))).toMatch(
      /<c:areaChart><c:grouping val="stacked"\/>.*<\/c:areaChart><c:barChart><c:barDir val="col"\/><c:grouping val="clustered"\/>/,
    );
    expect(partText(bytes, part("line"))).toMatch(
      /<c:areaChart><c:grouping val="stacked"\/>.*<c:axId val="4"\/><\/c:areaChart><c:lineChart>.*<c:legendEntry><c:idx val="1"\/><c:delete val="1"\/>/,
    );

    const restored = sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    // Without the sidecar the charts get new IDs; they keep their order.
    const read = (kind: ChartKind) => restored[KINDS.indexOf(kind)];
    expect(read("column")?.kind).toBe("column");
    expect(read("column")?.series[1]).toMatchObject({ kind: "line", secondaryAxis: true });
    expect(read("column")?.series[0]).not.toHaveProperty("kind");
    expect(read("column")?.series[0]).not.toHaveProperty("secondaryAxis");
    expect(read("column")?.axes).toMatchObject({
      y2: { max: 0.5, numberFormat: "0%", majorGridlines: true },
      y2Title: "Share",
      x2: { hidden: false },
      x2Title: "Period",
    });
    expect(read("area")).toMatchObject({ kind: "area", grouping: "stacked" });
    expect(read("area")?.series[1]).toMatchObject({ kind: "column" });
    expect(read("area")?.series[1]).not.toHaveProperty("grouping");
    expect(read("line")?.kind).toBe("line");
    expect(read("line")?.series[1]).toMatchObject({
      kind: "area",
      grouping: "stacked",
      secondaryAxis: true,
    });
    expect(read("line")?.axes).not.toHaveProperty("x2");
    expect(read("line")?.deletedLegendEntries).toEqual([0]);
  });

  // Excel 16.0.20625 saves each radar type as `c:radarChart`: Radar and Radar with Markers
  // with `c:radarStyle val="marker"` and each series's marker, none or its automatic circle,
  // Filled Radar with `filled` and no markers. A radar series has no `c:smooth`, the chart no
  // data table, and its value axis stays at the left with Categories in reverse order.
  it("round trips Radar, Radar with Markers and Filled Radar as Excel saves them", async () => {
    const snapshot = authored();
    const radar = (id: string, fields: Partial<ChartDefinition>): ChartDefinition => ({
      id,
      kind: "radar",
      legend: "top",
      anchor: { row: 0, col: 4, offsetX: 0, offsetY: 0, width: 640, height: 384 },
      series: [
        {
          nameRange: range("data", 0, 0),
          values: range("data", 1, 1, 2, 1),
          categories: range("data", 1, 0, 2, 0),
        },
        { name: "Other", values: range("data", 1, 2, 2, 2) },
      ],
      ...fields,
    });
    const markers = radar("markers", {});
    markers.series = markers.series.map((series) => ({ ...series, marker: {} }));
    const [data] = snapshot.sheets;
    if (!data) throw new Error("authored workbook has no sheet");
    data.charts = [
      radar("plain", { axes: { x: { reverse: true } }, dataTable: { legendKeys: true } }),
      markers,
      radar("filled", { radarFilled: true }),
    ];

    const bytes = await toXlsxWorkbook(snapshot);
    expect(packageProblems(bytes)).toEqual([]);
    const [plain_xml, markers_xml, filled_xml] = [1, 2, 3].map((index) =>
      partText(bytes, `xl/charts/sheetwrite-chart1-${index}.xml`),
    );
    const series = (xml = "") => xml.split("<c:ser>").slice(1);
    expect(plain_xml).toContain(
      '<c:radarChart><c:radarStyle val="marker"/><c:varyColors val="0"/>',
    );
    for (const entry of series(plain_xml)) {
      expect(entry).toContain('<c:marker><c:symbol val="none"/></c:marker>');
    }
    expect(plain_xml).not.toContain("<c:smooth");
    expect(plain_xml).not.toContain("<c:dTable>");
    expect(plain_xml).toMatch(/<c:valAx>.*?<c:axPos val="l"\/>/);
    expect(markers_xml).toContain('<c:radarStyle val="marker"/>');
    for (const entry of series(markers_xml)) {
      expect(entry).toContain('<c:marker><c:symbol val="circle"/><c:size val="5"/>');
    }
    expect(filled_xml).toContain('<c:radarChart><c:radarStyle val="filled"/>');
    expect(filled_xml).not.toContain("<c:marker>");

    const [plain, read_markers, filled] =
      sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    expect(plain?.kind).toBe("radar");
    expect(plain).not.toHaveProperty("radarFilled");
    expect(plain?.axes?.x?.reverse).toBe(true);
    expect(plain?.series.map((entry) => entry.marker?.symbol)).toEqual(["none", "none"]);
    expect(read_markers?.series.map((entry) => entry.marker?.symbol)).toEqual(["circle", "circle"]);
    expect(filled).toMatchObject({ kind: "radar", radarFilled: true });
  });

  // Excel colors automatic series with the theme part's accents; a workbook without a kept
  // theme part gets one, so Excel draws its charts in the workbook's colors.
  it("imports the workbook theme's colors and writes them where no theme part is kept", async () => {
    const theme_colors = {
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
    };
    const snapshot = authored();
    snapshot.workbook.themeColors = theme_colors;

    const bytes = await toXlsxWorkbook(snapshot);
    expect(partText(bytes, "xl/theme/theme1.xml")).toContain(
      '<a:accent1><a:srgbClr val="4472C4"/></a:accent1>',
    );
    expect(packageProblems(bytes)).toEqual([]);
    const restored = await fromXlsxWorkbook(withoutSidecar(bytes));
    expect(restored.workbook.themeColors).toEqual(theme_colors);
  });

  // Excel 16.0.20625 saves Top Right as `tr`, an overlaid legend as `overlay val="1"`, and a
  // deleted entry by its place in the legend, which runs bottom up on a bar chart.
  it("round trips Top Right, an overlaid legend and deleted entries as Excel numbers them", async () => {
    const snapshot = authored();
    const charts = sheetAt(snapshot).charts ?? [];
    const [column, bar] = charts;
    if (!column || !bar) throw new Error("authored workbook has no column and bar chart");
    Object.assign(column, { legend: "topRight", legendOverlay: true, deletedLegendEntries: [0] });
    Object.assign(bar, { deletedLegendEntries: [1] });

    const bytes = await toXlsxWorkbook(snapshot);
    expect(partText(bytes, "xl/charts/sheetwrite-chart1-1.xml")).toContain(
      '<c:legend><c:legendPos val="tr"/><c:legendEntry><c:idx val="0"/><c:delete val="1"/></c:legendEntry><c:overlay val="1"/><c:txPr>',
    );
    expect(partText(bytes, "xl/charts/sheetwrite-chart1-2.xml")).toContain(
      '<c:legendEntry><c:idx val="0"/><c:delete val="1"/></c:legendEntry>',
    );
    const [restored_column, restored_bar] =
      sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    expect(restored_column).toMatchObject({
      legend: "topRight",
      legendOverlay: true,
      deletedLegendEntries: [0],
    });
    expect(restored_bar?.deletedLegendEntries).toEqual([1]);
    expect(packageProblems(bytes)).toEqual([]);
  });

  // Excel 16.0.20625 drops a deleted legend entry from a chart without cached points, so a
  // store's export caches each series's name, categories and values, as Excel's save does.
  it("caches the points of a chart over cells when it exports a store", async () => {
    const store = SheetwriteStore.fromSnapshot(authored());
    const chart = partText(await toXlsxWorkbook(store), "xl/charts/sheetwrite-chart1-1.xml");
    store.dispose();
    expect(chart).toContain(
      '<c:f>&apos;O&apos;&apos;Brien sales&apos;!$A$1:$A$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Sales</c:v></c:pt></c:strCache>',
    );
    expect(chart).toContain(
      '<c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>2</c:v></c:pt><c:pt idx="1"><c:v>3</c:v></c:pt></c:numCache>',
    );
  });

  // Excel 16.0.20625 saves a chart title or an axis title nobody typed as a `c:title` without
  // `c:tx`, and draws it as "Chart Title", the series name on a pie, or "Axis Title".
  it("reads a title without text as the automatic title Excel draws", async () => {
    const without_text = (xml: string) =>
      xml.replaceAll(/<c:title><c:tx>.*?<\/c:tx>/g, "<c:title>");
    // A store's export caches the series names, as Excel's files do.
    const store = SheetwriteStore.fromSnapshot(authored());
    const exported = await toXlsxWorkbook(store);
    store.dispose();
    const bytes = editParts(withoutSidecar(exported), {
      "xl/charts/sheetwrite-chart1-1.xml": without_text,
      "xl/charts/sheetwrite-chart1-5.xml": without_text,
    });
    const charts = sheetAt(await fromXlsxWorkbook(bytes)).charts ?? [];
    const column = charts.find((chart) => chart.kind === "column");
    const pie = charts.find((chart) => chart.kind === "pie");
    expect(column?.title).toBe("Chart Title");
    expect(column?.axes).toMatchObject({ xTitle: "Axis Title", yTitle: "Axis Title" });
    expect(pie?.title).toBe("Sales");
  });

  // Excel 16.0.20625 saves Categories in reverse order as the category axis's
  // `orientation maxMin`, with the value axis at the top of a bar chart.
  it("round trips Categories in reverse order as Excel saves it", async () => {
    const snapshot = authored();
    const [column, bar] = sheetAt(snapshot).charts ?? [];
    if (!column || !bar) throw new Error("authored workbook has no column and bar chart");
    column.axes = { ...column.axes, x: { ...column.axes?.x, reverse: true } };
    bar.axes = { ...bar.axes, y: { ...bar.axes?.y, reverse: true } };
    const bytes = await toXlsxWorkbook(snapshot);
    const bar_xml = partText(bytes, "xl/charts/sheetwrite-chart1-2.xml");
    expect(bar_xml).toMatch(/<c:catAx>.*?<c:orientation val="maxMin"\/>.*?<\/c:catAx>/);
    expect(bar_xml).toMatch(/<c:valAx>.*?<c:axPos val="t"\/>/);
    expect(partText(bytes, "xl/charts/sheetwrite-chart1-1.xml")).toMatch(
      /<c:valAx>.*?<c:axPos val="r"\/>/,
    );
    const [restored_column, restored_bar] =
      sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    expect(restored_column?.axes?.x?.reverse).toBe(true);
    expect(restored_bar?.axes?.y?.reverse).toBe(true);
  });

  // Excel 16.0.20625 saves Cap, Compound and Join as `a:ln`'s `cap` and `cmpd` and its join
  // element, Smoothed line as `c:smooth val="1"`, and a marker's Fill and Border in its `c:spPr`.
  it("round trips line Cap, Join, Compound, Smoothed line and marker Fill and Border", async () => {
    const snapshot = authored();
    const line_chart = sheetAt(snapshot).charts?.find((chart) => chart.kind === "line");
    const [first] = line_chart?.series ?? [];
    if (!first) throw new Error("authored workbook has no line series");
    const scatter = sheetAt(snapshot).charts?.find((chart) => chart.kind === "scatter");
    const scatter_other = scatter?.series[1];
    // A scatter series with an all-Automatic line draws one, so its `{}` line must survive.
    if (scatter_other) scatter_other.line = {};
    Object.assign(first, {
      line: { color: "#c2410c", width: 4, cap: "square", join: "miter", compound: "thickThin" },
      smooth: true,
      marker: {
        symbol: "triangle",
        size: 9,
        fill: "#ffff00",
        line: { color: "#ff0000", width: 1.5 },
      },
    });
    const bytes = await toXlsxWorkbook(snapshot);
    const xml = partText(bytes, "xl/charts/sheetwrite-chart1-3.xml");
    expect(xml).toContain('<a:ln w="50800" cap="sq" cmpd="thickThin">');
    expect(xml).toContain('<a:miter lim="800000"/></a:ln>');
    expect(xml).toContain('<c:smooth val="1"/></c:ser>');
    expect(xml).toContain(
      '<c:marker><c:symbol val="triangle"/><c:size val="9"/><c:spPr><a:solidFill><a:srgbClr val="FFFF00"/></a:solidFill><a:ln w="19050"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr></c:marker>',
    );
    const restored = sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts?.find(
      (chart) => chart.kind === "line",
    );
    expect(restored?.series[0]).toMatchObject({
      line: { color: "#c2410c", width: 4, cap: "square", join: "miter", compound: "thickThin" },
      smooth: true,
      marker: {
        symbol: "triangle",
        size: 9,
        fill: "#ffff00",
        line: { color: "#ff0000", width: 1.5 },
      },
    });
  });

  // Excel 16.0.20625 saves a deleted axis as `c:delete val="1"`, Label Position
  // as `c:tickLblPos` (`low`, `high` or `none`), an area chart's
  // points on the tick marks as the value axis's `crossBetween midCat`, Gap Width and
  // Series Overlap on the plot, and dates as a `c:dateAx`; a bar chart without
  // `c:gapWidth` and `c:overlap` draws at 150 and 0.
  it("round trips deleted axes, label and axis position, gap width, overlap and date axes", async () => {
    const snapshot = authored();
    const charts = sheetAt(snapshot).charts ?? [];
    const by_kind = (kind: ChartKind) => {
      const found = charts.find((chart) => chart.kind === kind);
      if (!found) throw new Error(`no ${kind} chart`);
      return found;
    };
    const column = by_kind("column");
    column.axes = {
      ...column.axes,
      x: { ...column.axes?.x, labelPosition: "low" },
      y: { ...column.axes?.y, hidden: true, labelPosition: "high" },
    };
    Object.assign(column, { gapWidth: 0, overlap: 50 });
    const line = by_kind("line");
    line.axes = {
      ...line.axes,
      x: { ...line.axes?.x, onTickMarks: true, type: "text", labelPosition: "none" },
    };
    const bytes = await toXlsxWorkbook(snapshot);
    const column_xml = partText(bytes, "xl/charts/sheetwrite-chart1-1.xml");
    expect(column_xml).toMatch(/<c:valAx>.*?<c:delete val="1"\/>/);
    expect(column_xml).toMatch(
      /<c:catAx>.*?<c:tickLblPos val="low"\/>.*?<c:valAx>.*?<c:tickLblPos val="high"\/>/,
    );
    expect(column_xml).toContain('<c:gapWidth val="0"/><c:overlap val="50"/>');
    const line_xml = partText(bytes, "xl/charts/sheetwrite-chart1-3.xml");
    expect(line_xml).toContain('<c:crossBetween val="midCat"/>');
    expect(line_xml).toContain('<c:auto val="0"/>');
    expect(partText(bytes, "xl/charts/sheetwrite-chart1-4.xml")).toContain(
      '<c:crossBetween val="midCat"/>',
    );
    const restored = sheetAt(await fromXlsxWorkbook(withoutSidecar(bytes))).charts ?? [];
    const restored_column = restored.find((chart) => chart.kind === "column");
    expect(restored_column).toMatchObject({
      gapWidth: 0,
      overlap: 50,
      axes: { x: { labelPosition: "low" }, y: { hidden: true, labelPosition: "high" } },
    });
    expect(restored.find((chart) => chart.kind === "line")?.axes?.x).toMatchObject({
      onTickMarks: true,
      type: "text",
      labelPosition: "none",
    });
    // An area chart's default, on the tick marks, reads back as the default.
    expect(restored.find((chart) => chart.kind === "area")?.axes?.x?.onTickMarks).toBeUndefined();

    const absent = editParts(withoutSidecar(bytes), {
      "xl/charts/sheetwrite-chart1-2.xml": (xml) =>
        xml.replace('<c:gapWidth val="219"/><c:overlap val="-27"/>', ""),
    });
    const bar = sheetAt(await fromXlsxWorkbook(absent)).charts?.find(
      (chart) => chart.kind === "bar",
    );
    expect(bar).toMatchObject({ gapWidth: 150, overlap: 0 });
  });

  it("writes a date axis for date categories when it exports a store", async () => {
    const snapshot = book([
      sheet(
        "dates",
        "Dates",
        [
          [46024, 1],
          [46026, 2],
          [46028, 3],
        ],
        {
          columns: [
            { key: "c0", header: "C0", width: 80, type: "date", numberFormat: "m/d/yyyy" },
            { key: "c1", header: "C1", width: 80, type: "number" },
          ],
          charts: [
            {
              id: "dated",
              kind: "column",
              anchor: { row: 0, col: 1, offsetX: 0, offsetY: 0, width: 400, height: 240 },
              series: [
                { values: range("dates", 0, 1, 2, 1), categories: range("dates", 0, 0, 2, 0) },
              ],
            },
          ],
        },
      ),
    ]);
    const store = SheetwriteStore.fromSnapshot(snapshot);
    const xml = partText(await toXlsxWorkbook(store), "xl/charts/sheetwrite-chart1-1.xml");
    store.dispose();
    expect(xml).toContain("<c:dateAx>");
    expect(xml).not.toContain("noMultiLvlLbl");
  });

  it("writes no drawing or chart part for a workbook without charts", async () => {
    const snapshot = authored();
    delete sheetAt(snapshot).charts;
    const bytes = await toXlsxWorkbook(snapshot);
    expect(partNames(bytes).filter((part) => /drawing|chart/.test(part))).toEqual([]);
  });

  it("imports one chart per part when thousands of anchors repeat it or have no chart", async () => {
    const bytes = withoutSidecar(await toXlsxWorkbook(authored()));
    const drawing = partText(bytes, DRAWING);
    const anchor = drawing.match(/<xdr:oneCellAnchor\b[^>]*>[\s\S]*?<\/xdr:oneCellAnchor>/)?.[0];
    if (!anchor) throw new Error("authored drawing has no one-cell anchor");
    const repeats = 1_500;
    // Full-sheet two-cell spans without a frame size would make anchor sizing walk every column.
    const unlinked = anchor
      .replace(/<c:chart\b[^>]*\/>/, "")
      .replaceAll("oneCellAnchor", "twoCellAnchor")
      .replace(
        /<xdr:ext\b[^>]*\/>/,
        "<xdr:to><xdr:col>16383</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1048575</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>",
      );
    const edited = editParts(
      bytes,
      {
        [DRAWING]: drawing.replace(
          "</xdr:wsDr>",
          `${anchor.repeat(repeats)}${unlinked.repeat(repeats)}</xdr:wsDr>`,
        ),
      },
      0,
    );
    const { warnings, onWarning: on_warning } = collectWarnings();

    const imported = await fromXlsxWorkbook(edited, { onWarning: on_warning });

    expect(sheetAt(imported).charts).toHaveLength(KINDS.length);
    // The repeated frames share one chart part, so the host gets one warning, not one per frame.
    expect(warnings.filter((warning) => warning.code === "unsupported-feature")).toHaveLength(1);
    expect(packageProblems(await toXlsxWorkbook(imported))).toEqual([]);
  }, 5_000);

  it("imports the Excel-made line chart fixture and keeps it through a cell edit", async () => {
    const snapshot = await fromXlsxWorkbook(await fixture("preserve-WithChart.xlsx"));
    const owner = snapshot.sheets.find((entry) => entry.charts?.length);
    const source = sheetNamed(snapshot, "Sheet1");
    if (!owner) throw new Error("Excel chart fixture did not import its chart");
    const chart = owner.charts?.[0];

    expect(chart?.kind).toBe("line");
    expect(chart?.series).toEqual([
      // The file has no markers or smoothing, so Excel draws its automatic markers, smoothed.
      { name: "1st Column", values: range(source.id, 0, 0, 5, 0), marker: {}, smooth: true },
      { name: "2nd Column", values: range(source.id, 0, 1, 5, 1), marker: {}, smooth: true },
    ]);
    // `xdr:rowOff` 19049 EMU is 2 px at 9525 EMU per pixel.
    expect(chart?.anchor).toMatchObject({ row: 0, col: 0, offsetX: 0 });
    expect(chart?.anchor.offsetY).toBeCloseTo(2, 3);
    expect(chart?.anchor.width).toBeGreaterThan(0);
    expect(chart?.anchor.height).toBeGreaterThan(0);
    // A Sheetwrite chart owns its parts, so they are not also kept opaque.
    expect(
      snapshot.workbook.xlsxSource?.parts.some((part) => part.name.includes("chart")),
    ).not.toBe(true);

    // Kept charts are dropped after a cell edit; a Sheetwrite chart is written again.
    const store = SheetwriteStore.fromSnapshot(snapshot);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: source.id, row: 0, col: 0 },
          value: { kind: "literal", value: 9 },
        },
      ],
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(store, { onWarning: on_warning });
    expect(warnings.filter((warning) => warning.part?.includes("chart"))).toEqual([]);
    expect(packageProblems(saved)).toEqual([]);
    expect(portable(await fromXlsxWorkbook(withoutSidecar(saved)), owner.name)).toEqual(
      portable(as_written(snapshot), owner.name),
    );
    store.dispose();
  });

  it("adds a new chart to a sheet's kept image drawing instead of a second drawing", async () => {
    // A cropped picture stays the file's own drawing.
    const cropped = editParts(await fixture("preserve-picture.xlsx"), {
      "xl/drawings/drawing1.xml": (xml) =>
        xml.replace(
          "<a:stretch ",
          '<a:srcRect l="10000" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/><a:stretch ',
        ),
    });
    const snapshot = await fromXlsxWorkbook(cropped);
    const first = sheetAt(snapshot);
    first.charts = [
      {
        id: "new-chart",
        kind: "pie",
        anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 200, height: 150 },
        series: [{ values: range(first.id, 0, 0) }],
      },
    ];

    const saved = await toXlsxWorkbook(snapshot);
    const drawing = partText(saved, "xl/drawings/drawing1.xml");
    const reopened = await fromXlsxWorkbook(saved);

    expect(packageProblems(saved)).toEqual([]);
    expect(drawing_count(saved)).toBe(1);
    expect(drawing).toContain("xdr:pic");
    expect(drawing).toContain('name="new-chart"');
    expect(partNames(saved)).toContain("xl/media/10000000000006450000032120C875D8.jpg");
    expect(sheetAt(reopened).charts).toEqual(first.charts);
    expect(reopened.workbook.xlsxSource?.parts.some((part) => part.name.endsWith(".jpg"))).toBe(
      true,
    );
  });

  it("keeps charts the model cannot hold beside Sheetwrite charts in one drawing", async () => {
    const unsupported = "xl/charts/sheetwrite-chart1-2.xml";
    const edited = editParts(await toXlsxWorkbook(authored()), {
      [unsupported]: (xml) => xml.replaceAll("c:barChart", "c:bar3DChart"),
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await fromXlsxWorkbook(withoutSidecar(edited), { onWarning: on_warning });
    const supported = KINDS.filter((kind) => kind !== "bar");

    expect(sheetAt(imported).charts?.map((chart) => chart.kind)).toEqual(supported);
    expect(warnings).toContainEqual(
      expect.objectContaining({ code: "unsupported-feature", part: unsupported }),
    );
    expect(imported.workbook.xlsxSource?.parts.map((part) => part.name)).toContain(unsupported);

    // The kept chart's part name is the one export would generate first; export must pick another.
    const exported = await toXlsxWorkbook(imported);
    expect(packageProblems(exported)).toEqual([]);
    expect(drawing_count(exported)).toBe(1);
    expect(partText(exported, unsupported)).toContain("bar3DChart");
    const restored = await fromXlsxWorkbook(withoutSidecar(exported));
    expect(sheetAt(restored).charts?.map((chart) => chart.kind)).toEqual(supported);
  });

  it("sizes two-cell anchors from default and explicit column and row sizes", async () => {
    const bytes = withoutSidecar(await toXlsxWorkbook(authored()));
    const drawing = partText(bytes, DRAWING);
    const frame = drawing.match(/<xdr:graphicFrame\b[\s\S]*?<\/xdr:graphicFrame>/)?.[0];
    if (!frame) throw new Error("authored drawing has no chart frame");
    const marker = (row: number, col: number, offset: number) =>
      `<xdr:col>${col}</xdr:col><xdr:colOff>${offset}</xdr:colOff><xdr:row>${row}</xdr:row><xdr:rowOff>${offset}</xdr:rowOff>`;
    const namespaces = drawing.match(/<xdr:oneCellAnchor([^>]*)>/)?.[1] ?? "";
    const anchor = `<xdr:twoCellAnchor${namespaces}><xdr:from>${marker(0, 0, 9525)}</xdr:from><xdr:to>${marker(1_000, 300, 19050)}</xdr:to>${frame}<xdr:clientData/></xdr:twoCellAnchor>`;
    const imported = await fromXlsxWorkbook(
      editParts(bytes, {
        [DRAWING]: (xml) => xml.replace(/<xdr:oneCellAnchor\b[\s\S]*<\/xdr:oneCellAnchor>/, anchor),
        "xl/worksheets/sheet1.xml":
          '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cols><col min="2" max="2" width="20" customWidth="1"/></cols><sheetData><row r="2" ht="30" customHeight="1"/></sheetData></worksheet>',
      }),
    );

    expect(sheetAt(imported).charts?.[0]?.anchor).toEqual({
      row: 0,
      col: 0,
      offsetX: 1,
      offsetY: 1,
      width: 300 * 64 + (75 - 64) + (140 - 64) + 1,
      height: 1_000 * 20 + (40 - 20) + 1,
    });
  });

  it("keeps the charts of a worksheet editable in a workbook with a dashboard", async () => {
    const [worksheet] = authored().sheets;
    if (!worksheet) throw new Error("authored workbook has no sheet");
    const board = sheet("board", "Board", [], { kind: "dashboard", rowCount: 0, columns: [] });
    const bytes = await toXlsxWorkbook(book([worksheet, board]));

    const opened = await fromXlsxWorkbook(bytes);
    const again = await fromXlsxWorkbook(await toXlsxWorkbook(opened));

    const kinds = (snapshot: WorkbookSnapshot) =>
      sheetAt(snapshot).charts?.map((chart) => chart.kind);
    expect({ opened: kinds(opened), again: kinds(again) }).toEqual({ opened: KINDS, again: KINDS });
  });

  it("reads a chart without checking the columns of the workbook again", async () => {
    /** How many fields of untrusted data the import of `charts` charts beside `count` columns checks. */
    const checks = async (charts: number, count: number): Promise<number> => {
      const snapshot = authored();
      const owner = sheetAt(snapshot);
      const [chart] = owner.charts ?? [];
      if (!chart) throw new Error("authored workbook has no chart");
      owner.columns = columns(count);
      owner.charts = Array.from({ length: charts }, (_, index) => ({ ...chart, id: `c${index}` }));
      const bytes = withoutSidecar(await toXlsxWorkbook(snapshot));

      const check = spyOn(Object, "getPrototypeOf");
      try {
        await fromXlsxWorkbook(bytes);
        return check.mock.calls.length;
      } finally {
        check.mockRestore();
      }
    };

    const for_columns = (await checks(1, 210)) - (await checks(1, 10));
    expect((await checks(20, 210)) - (await checks(20, 10))).toBe(for_columns);
  });

  it("does not parse further chart parts once the sheet chart limit is full", async () => {
    const snapshot = authored();
    const owner = sheetAt(snapshot);
    const [chart] = owner.charts ?? [];
    if (!chart) throw new Error("authored workbook has no chart");
    owner.charts = Array.from({ length: 100 }, (_, index) => ({ ...chart, id: `chart-${index}` }));
    const bytes = withoutSidecar(await toXlsxWorkbook(snapshot));
    const anchor = partText(bytes, DRAWING).match(
      /<xdr:oneCellAnchor\b[^>]*>[\s\S]*?<\/xdr:oneCellAnchor>/,
    )?.[0];
    if (!anchor) throw new Error("authored drawing has no chart anchor");
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await fromXlsxWorkbook(
      editParts(bytes, {
        [DRAWING]: (xml) =>
          xml.replace(
            "</xdr:wsDr>",
            `${anchor.replace('r:id="rId1"', 'r:id="overflow"')}</xdr:wsDr>`,
          ),
        "xl/drawings/_rels/sheetwrite-drawing1.xml.rels": (xml) =>
          xml.replace(
            "</Relationships>",
            '<Relationship Id="overflow" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="/xl/charts/overflow.xml"/></Relationships>',
          ),
        "xl/charts/overflow.xml": "<not-well-formed",
      }),
      { onWarning: on_warning },
    );

    expect(sheetAt(imported).charts).toHaveLength(100);
    expect(warnings).toContainEqual(
      expect.objectContaining({ code: "unsupported-feature", part: "xl/charts/overflow.xml" }),
    );
    expect(imported.workbook.xlsxSource?.parts.map((part) => part.name)).toContain(
      "xl/charts/overflow.xml",
    );
  });

  it("reads and writes back series of literal points, as Excel saves an array constant", async () => {
    const chart_part = "xl/charts/sheetwrite-chart1-1.xml";
    // Excel's XML for Select Data › Series values ={-2,5} and labels ={"Speed","Power"}.
    const literal = editParts(await toXlsxWorkbook(authored()), {
      [chart_part]: (xml) =>
        xml
          .replace(
            /<c:cat><c:strRef>.*?<\/c:strRef><\/c:cat>/,
            '<c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>Speed</c:v></c:pt><c:pt idx="1"><c:v>Power</c:v></c:pt></c:strLit></c:cat>',
          )
          .replace(
            /<c:val><c:numRef>.*?<\/c:numRef><\/c:val>/,
            '<c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>-2</c:v></c:pt><c:pt idx="2"><c:v>5</c:v></c:pt></c:numLit></c:val>',
          ),
    });

    const imported = await fromXlsxWorkbook(withoutSidecar(literal));
    const series = sheetAt(imported).charts?.[0]?.series[0];
    expect(series?.values).toEqual([-2, null, 5]);
    expect(series?.categories).toEqual(["Speed", "Power"]);

    const exported = await toXlsxWorkbook(imported);
    expect(packageProblems(exported)).toEqual([]);
    const restored = await fromXlsxWorkbook(withoutSidecar(exported));
    expect(sheetAt(restored).charts?.[0]?.series[0]).toEqual(series);
    const written = partText(exported, chart_part);
    expect(written).toContain("<c:cat><c:strLit>");
    expect(written).toContain("<c:val><c:numLit>");
  });

  it("reads series ranges written with lower-case column letters", async () => {
    const bytes = await toXlsxWorkbook(authored());
    const expected = await fromXlsxWorkbook(withoutSidecar(bytes));
    const chart_part = "xl/charts/sheetwrite-chart1-1.xml";
    const lowered = editParts(bytes, {
      [chart_part]: (xml) =>
        xml.replace(
          /<c:f>([^<]*)<\/c:f>/g,
          (_formula: string, source: string) =>
            `<c:f>${source.replace(/\$([A-Z]{1,3})\$/g, (column: string) => column.toLowerCase())}</c:f>`,
        ),
    });
    expect(partText(lowered, chart_part)).toMatch(/<c:f>[^<]*\$[a-z]+\$/);

    const imported = await fromXlsxWorkbook(withoutSidecar(lowered));
    expect(sheetAt(imported).charts?.[0]?.series).toEqual(
      sheetAt(expected).charts?.[0]?.series ?? [],
    );
  });
});
