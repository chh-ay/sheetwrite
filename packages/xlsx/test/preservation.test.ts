import { beforeAll, describe, expect, it } from "bun:test";

import {
  DEFAULT_XLSX_RESOURCE_LIMITS,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
  validateWorkbookSnapshot,
  type WorkbookSnapshot,
  type XlsxSourceSnapshot,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";
import { deflateSync, strFromU8, strToU8, unzipSync, zipSync } from "fflate";

import { xlsxAddon } from "../src/index.js";
import { packageProblems } from "./raw-opc.js";
import {
  collectWarnings,
  editParts,
  fixture,
  partNames,
  partText,
  patchEntries,
} from "./workbook-fixtures.js";

const corpus = (await Bun.file(
  new URL("fixtures/preserve-corpus.json", import.meta.url),
).json()) as {
  fixtures: { file: string; sha256: string }[];
};
const PACKAGE_RELATIONSHIPS = "http://schemas.openxmlformats.org/package/2006/relationships";
const IMAGE = "xl/media/10000000000006450000032120C875D8.jpg";
/** The picture sample with its picture cropped, which Sheetwrite keeps as the file's own parts. */
const OPAQUE_PICTURE_SAMPLE = "preserve-picture.xlsx (cropped)";
const DRAWING = "xl/drawings/drawing1.xml";
type RetainedPart = XlsxSourceSnapshot["parts"][number];

async function checked_fixture(file: string): Promise<Uint8Array> {
  const entry = corpus.fixtures.find((candidate) => candidate.file === file);
  if (!entry) throw new Error(`${file} is not in preserve-corpus.json`);
  const bytes = await fixture(file);
  expect(new Bun.CryptoHasher("sha256").update(bytes).digest("hex")).toBe(entry.sha256);
  return bytes;
}

/** What a relationships part says: each id with its type and the part or address it names. */
function links_of(name: string, bytes: Uint8Array): string[] {
  const folder = `/${name.replace(/_rels\/[^/]*$/u, "")}`;
  return [...strFromU8(bytes).matchAll(/<Relationship [^>]*>/gu)]
    .map(([link]) => {
      const [id, type, target = ""] = ["Id", "Type", "Target"].map(
        (attribute) => new RegExp(` ${attribute}="([^"]*)"`, "u").exec(link)?.[1],
      );
      const is_external = link.includes('TargetMode="External"');
      const place = is_external ? target : new URL(target, `file://${folder}`).pathname;
      return `${id} ${type} ${place}`;
    })
    .sort();
}

/** Compression method, CRC and compressed payload of every entry, read straight from the ZIP records. */
function raw_entries(bytes: Uint8Array) {
  const entries = new Map<string, { method: number; crc32: number; data: Uint8Array }>();
  patchEntries(bytes, ({ view, central, local, name }) => {
    const start = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
    entries.set(name, {
      method: view.getUint16(central + 10, true),
      crc32: view.getUint32(central + 16, true),
      data: bytes.subarray(start, start + view.getUint32(central + 20, true)),
    });
  });
  expect(entries.size).toBeGreaterThan(0);
  return entries;
}

/** Every part as it lies in the file, compressed; of a relationships part, what it says. */
function kept_parts(bytes: Uint8Array) {
  const parts = unzipSync(bytes);
  return new Map(
    [...raw_entries(bytes)].map(([name, entry]) => [
      name,
      name.endsWith(".rels") ? links_of(name, parts[name] ?? new Uint8Array()) : entry,
    ]),
  );
}

const dropped_targets = (warnings: readonly XlsxWorkbookWarning[]) =>
  warnings.flatMap((warning) =>
    warning.message.startsWith("Preserved XLSX part graph") && warning.part ? [warning.part] : [],
  );

/** Replace the value of the first stored cell, as a host editing persisted JSON would. */
function edit_first_cell(snapshot: WorkbookSnapshot, value: string): WorkbookSnapshot {
  const edited = structuredClone(snapshot);
  const cell = edited.sheets.flatMap((entry) => entry.cells.flatMap((block) => block.cells))[0];
  if (!cell) throw new Error("fixture has no cells");
  cell.value = { kind: "literal", value };
  return edited;
}

/** A store over `bytes` with `patches` applied to its first sheet. */
async function edited_store(
  bytes: Uint8Array,
  ...patches: ("value" | "addRows" | "removeSheet")[]
) {
  const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(bytes));
  const sheet = store.exportSnapshot().sheets[0]?.id ?? "";
  store.applyTransaction({
    patches: patches.map((patch) =>
      patch === "value"
        ? {
            op: "set" as const,
            addr: { sheet, row: 0, col: 0 },
            value: { kind: "literal" as const, value: "edited" },
          }
        : patch === "addRows"
          ? { op: "addRows" as const, sheet, at: 0, count: 1 }
          : { op: "removeSheet" as const, sheet },
    ),
  });
  return store;
}

/** The pivot sample with Show All Items on its row fields, which no pivot definition can hold. */
const OPAQUE_PIVOT_SAMPLE = "preserve-ExcelPivotTableSample.xlsx (show all items)";
/** The chart sample drawn in 3-D, which no chart definition can hold. */
const OPAQUE_CHART_SAMPLE = "preserve-WithChart.xlsx (3-D line)";
/** The opaque pivot sample with a slicer over the PivotTable of Tabelle3, whose Excel sheet number is 4. */
const PIVOT_SLICER_SAMPLE = "preserve-ExcelPivotTableSample.xlsx (show all items, slicer)";
/** The pivot sample whose table Tabelle1 is a query table over its Access connection. */
const QUERY_TABLE_SAMPLE = "preserve-ExcelPivotTableSample.xlsx (query table)";
const X14 = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const SLICER_SHAPE = `<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:AlternateContent><mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14"><xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>8</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Field1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/drawing/2010/slicer"><sle:slicer xmlns:sle="http://schemas.microsoft.com/office/drawing/2010/slicer" name="Field1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></mc:Choice></mc:AlternateContent></xdr:wsDr>`;

/** A corpus fixture, or a sample rewritten so its charts, pictures or pivots stay opaque parts. */
async function load(file: string): Promise<Uint8Array> {
  if (file === OPAQUE_PICTURE_SAMPLE) {
    return editParts(await checked_fixture("preserve-picture.xlsx"), {
      [DRAWING]: (xml) =>
        xml.replace(
          "<a:stretch ",
          '<a:srcRect l="10000" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/><a:stretch ',
        ),
    });
  }
  if (file === OPAQUE_CHART_SAMPLE) {
    return editParts(await checked_fixture("preserve-WithChart.xlsx"), {
      "xl/charts/chart1.xml": (xml) => xml.replaceAll("c:lineChart>", "c:line3DChart>"),
    });
  }
  if (file === PIVOT_SLICER_SAMPLE) {
    const override = (part: string, type: string) =>
      `<Override PartName="/${part}" ContentType="${type}"/>`;
    return editParts(await load(OPAQUE_PIVOT_SAMPLE), {
      "[Content_Types].xml": (xml) =>
        xml.replace(
          "</Types>",
          override("xl/slicerCaches/slicerCache1.xml", "application/vnd.ms-excel.slicerCache+xml") +
            override("xl/slicers/slicer1.xml", "application/vnd.ms-excel.slicer+xml") +
            override(
              "xl/drawings/drawing1.xml",
              "application/vnd.openxmlformats-officedocument.drawing+xml",
            ) +
            "</Types>",
        ),
      "xl/workbook.xml": (xml) =>
        xml.replace(
          "<extLst>",
          `<extLst><ext uri="{BBE1A952-AA13-448e-AADC-164F8A28A991}" xmlns:x14="${X14}"><x14:slicerCaches><x14:slicerCache r:id="rId20"/></x14:slicerCaches></ext>`,
        ),
      "xl/_rels/workbook.xml.rels": (xml) =>
        xml.replace(
          "</Relationships>",
          '<Relationship Id="rId20" Type="http://schemas.microsoft.com/office/2007/relationships/slicerCache" Target="slicerCaches/slicerCache1.xml"/></Relationships>',
        ),
      "xl/pivotCache/pivotCacheDefinition2.xml": (xml) =>
        xml.replace("<x14:pivotCacheDefinition/>", '<x14:pivotCacheDefinition pivotCacheId="1"/>'),
      "xl/worksheets/sheet3.xml": (xml) =>
        xml.replace(
          "</worksheet>",
          `<drawing r:id="rId2"/><extLst><ext uri="{A8765BA9-456A-4dab-B4F3-ACF838C121DE}" xmlns:x14="${X14}"><x14:slicerList><x14:slicer r:id="rId3"/></x14:slicerList></ext></extLst></worksheet>`,
        ),
      "xl/worksheets/_rels/sheet3.xml.rels": (xml) =>
        xml.replace(
          "</Relationships>",
          '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/><Relationship Id="rId3" Type="http://schemas.microsoft.com/office/2007/relationships/slicer" Target="../slicers/slicer1.xml"/></Relationships>',
        ),
      "xl/slicerCaches/slicerCache1.xml": `<slicerCacheDefinition xmlns="${X14}" name="Slicer_Field1" sourceName="Field1"><pivotTables><pivotTable tabId="4" name="PivotTable1"/></pivotTables><data><tabular pivotCacheId="1"><items count="1"><i x="0" s="1"/></items></tabular></data></slicerCacheDefinition>`,
      "xl/slicers/slicer1.xml": `<slicers xmlns="${X14}"><slicer name="Field1" cache="Slicer_Field1" caption="Field1" rowHeight="241300"/></slicers>`,
      "xl/drawings/drawing1.xml": SLICER_SHAPE,
    });
  }
  if (file === QUERY_TABLE_SAMPLE) {
    return editParts(await checked_fixture("preserve-ExcelPivotTableSample.xlsx"), {
      "[Content_Types].xml": (xml) =>
        xml.replace(
          "</Types>",
          '<Override PartName="/xl/queryTables/queryTable1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.queryTable+xml"/></Types>',
        ),
      "xl/tables/table1.xml": (xml) =>
        xml
          .replace('ref="E1:G4"', 'ref="E1:G4" tableType="queryTable"')
          .replace(/<tableColumn id="(\d)"/g, '<tableColumn id="$1" queryTableFieldId="$1"'),
      "xl/tables/_rels/table1.xml.rels": `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="${PACKAGE_RELATIONSHIPS}"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/queryTable" Target="../queryTables/queryTable1.xml"/></Relationships>`,
      "xl/queryTables/queryTable1.xml": `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><queryTable xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="test" connectionId="1" autoFormatId="16" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="0"><queryTableRefresh nextId="4"><queryTableFields count="3"><queryTableField id="1" name="Field1" tableColumnId="1"/><queryTableField id="2" name="Field2" tableColumnId="2"/><queryTableField id="3" name="Field3" tableColumnId="3"/></queryTableFields></queryTableRefresh></queryTable>`,
    });
  }
  if (file !== OPAQUE_PIVOT_SAMPLE) return checked_fixture(file);
  const show_all = (xml: string) =>
    xml.replace(
      '<pivotField axis="axisRow" showAll="0">',
      '<pivotField axis="axisRow" showAll="1">',
    );
  return editParts(await checked_fixture("preserve-ExcelPivotTableSample.xlsx"), {
    "xl/pivotTables/pivotTable1.xml": show_all,
    "xl/pivotTables/pivotTable2.xml": show_all,
  });
}

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("XLSX unmodelled-part preservation", () => {
  it.each([
    [
      OPAQUE_CHART_SAMPLE,
      [
        "xl/charts/chart1.xml",
        DRAWING,
        "xl/drawings/_rels/drawing1.xml.rels",
        "xl/theme/theme1.xml",
      ],
    ],
    [
      OPAQUE_PIVOT_SAMPLE,
      [
        "xl/pivotTables/pivotTable1.xml",
        "xl/pivotCache/pivotCacheDefinition1.xml",
        "xl/pivotCache/pivotCacheRecords1.xml",
        "xl/connections.xml",
      ],
    ],
    [OPAQUE_PICTURE_SAMPLE, [DRAWING, IMAGE]],
    ["preserve-SimpleMacro.xlsm", ["xl/vbaProject.bin"]],
    [
      "preserve-54399.xlsx",
      [
        "customXml/item1.xml",
        "customXml/itemProps1.xml",
        "customXml/_rels/item1.xml.rels",
        "docProps/custom.xml",
      ],
    ],
    ["preserve-CustomXMLMappings.xlsx", ["xl/xmlMaps.xml", "xl/tables/tableSingleCells1.xml"]],
  ])(
    "keeps the compressed bytes of %s parts and a valid package on open and save",
    async (file, parts) => {
      const original = await load(file);
      const snapshot = await fromXlsxWorkbook(original);
      const saved = await toXlsxWorkbook(snapshot);
      const before = kept_parts(original);
      const after = kept_parts(saved);
      for (const part of parts) expect(after.get(part)).toEqual(before.get(part));
      expect(packageProblems(saved)).toEqual([]);
      const names = (entry: WorkbookSnapshot) =>
        entry.workbook.xlsxSource?.parts.map((part) => part.name).sort();
      expect(names(await fromXlsxWorkbook(saved))).toEqual(names(snapshot));
    },
  );

  it("writes pivot caches after calcPr with ids that resolve", async () => {
    const saved = await toXlsxWorkbook(await fromXlsxWorkbook(await load(OPAQUE_PIVOT_SAMPLE)));
    expect(partText(saved, "xl/workbook.xml")).toMatch(
      /<calcPr [^>]*\/><pivotCaches><pivotCache cacheId="\d+" r:id="rId\d+"\/>/,
    );
  });

  it("drops charts and pivots after a store edit on any sheet, with a warning", async () => {
    for (const [file, target] of [
      [OPAQUE_CHART_SAMPLE, DRAWING],
      [OPAQUE_PIVOT_SAMPLE, "xl/pivotCache/pivotCacheDefinition1.xml"],
    ] as const) {
      const store = await edited_store(await load(file), "value");
      const { warnings, onWarning: on_warning } = collectWarnings();
      const saved = await toXlsxWorkbook(store, { onWarning: on_warning });

      expect(dropped_targets(warnings)).toContain(target);
      expect(partNames(saved).some((part) => /chart|pivot/i.test(part))).toBe(false);
      expect(partText(saved, "xl/workbook.xml")).not.toContain("pivotCaches");
      expect(packageProblems(saved)).toEqual([]);
      store.dispose();
    }
  });

  it("keeps a slicer over a kept PivotTable under its new sheet number, and drops it with its shape after an edit", async () => {
    const original = await load(PIVOT_SLICER_SAMPLE);
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(await fromXlsxWorkbook(original, { onWarning: on_warning }));
    expect(
      warnings.filter((warning) => /slicer/i.test(`${warning.message} ${warning.part}`)),
    ).toEqual([]);
    expect(packageProblems(saved)).toEqual([]);
    // Tabelle3 is Excel sheet 4 in the file and sheet 3 in the export.
    expect(partText(saved, "xl/slicerCaches/slicerCache1.xml")).toContain(
      '<pivotTable tabId="3" name="PivotTable1"/>',
    );
    for (const part of ["xl/slicers/slicer1.xml", DRAWING]) {
      expect(kept_parts(saved).get(part)).toEqual(kept_parts(original).get(part));
    }
    expect(partText(saved, "xl/workbook.xml")).toContain(
      '<ext uri="{BBE1A952-AA13-448e-AADC-164F8A28A991}"',
    );
    expect(partText(saved, "xl/worksheets/sheet3.xml")).toContain(
      '<ext uri="{A8765BA9-456A-4dab-B4F3-ACF838C121DE}"',
    );

    const store = await edited_store(original, "value");
    const edited = collectWarnings();
    const without = await toXlsxWorkbook(store, { onWarning: edited.onWarning });
    expect(dropped_targets(edited.warnings)).toEqual(
      expect.arrayContaining(["xl/slicerCaches/slicerCache1.xml", "xl/slicers/slicer1.xml"]),
    );
    expect(partNames(without).some((part) => /slicer/i.test(part))).toBe(false);
    expect(partText(without, DRAWING)).not.toContain("sle:slicer");
    expect(packageProblems(without)).toEqual([]);
    store.dispose();
  });

  it("writes a query table back unchanged with its connection and table binding", async () => {
    const original = await load(QUERY_TABLE_SAMPLE);
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(await fromXlsxWorkbook(original), { onWarning: on_warning });
    expect(dropped_targets(warnings)).toEqual([]);
    expect(packageProblems(saved)).toEqual([]);
    expect(unzipSync(saved)["xl/queryTables/queryTable1.xml"]).toEqual(
      unzipSync(original)["xl/queryTables/queryTable1.xml"],
    );
    expect(kept_parts(saved).get("xl/connections.xml")).toEqual(
      kept_parts(original).get("xl/connections.xml"),
    );
    const table = partText(saved, "xl/tables/table1.xml");
    expect(table).toContain('tableType="queryTable"');
    expect(table).toContain(
      '<tableColumn id="3" uniqueName="3" name="Field3" queryTableFieldId="3"',
    );
    expect(partText(saved, "xl/tables/_rels/table1.xml.rels")).toContain(
      'Target="/xl/queryTables/queryTable1.xml"',
    );
  });

  it("keeps VBA, customXml and themes across store edits", async () => {
    for (const [file, part] of [
      ["preserve-SimpleMacro.xlsm", "xl/vbaProject.bin"],
      ["preserve-54399.xlsx", "customXml/item1.xml"],
    ] as const) {
      const original = await checked_fixture(file);
      const store = await edited_store(original, "value", "addRows");
      const saved = await toXlsxWorkbook(store);
      for (const kept of [part, "xl/theme/theme1.xml"]) {
        expect(kept_parts(saved).get(kept)).toEqual(kept_parts(original).get(kept));
      }
      expect(packageProblems(saved)).toEqual([]);
      store.dispose();
    }
  });

  it("keeps images across value edits and drops them when their sheet's rows move or the sheet goes", async () => {
    const picture = await load(OPAQUE_PICTURE_SAMPLE);
    const store = await edited_store(picture, "value");
    expect(partNames(await toXlsxWorkbook(store))).toContain(IMAGE);
    store.dispose();

    const moved = await edited_store(picture, "addRows");
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(moved, { onWarning: on_warning });
    expect(partNames(saved)).not.toContain(IMAGE);
    expect(dropped_targets(warnings)).toEqual([DRAWING]);
    expect(packageProblems(saved)).toEqual([]);
    moved.dispose();

    const removed = await edited_store(picture, "removeSheet");
    const without_sheet = await toXlsxWorkbook(removed);
    expect(partNames(without_sheet).some((part) => part.startsWith("xl/drawings/"))).toBe(false);
    expect(removed.exportSnapshot().workbook.xlsxSource?.dropped).toEqual([DRAWING]);
    expect(packageProblems(without_sheet)).toEqual([]);
    removed.dispose();
  });

  it("distinguishes formula source from a literal with identical text", async () => {
    const with_formula = editParts(await load(OPAQUE_CHART_SAMPLE), {
      "xl/worksheets/sheet1.xml": (xml) =>
        xml.replace(/<c\b[^>]*r="A1"[^>]*>[\s\S]*?<\/c>/, '<c r="A1"><f>1+1</f><v>2</v></c>'),
    });
    const edited = structuredClone(await fromXlsxWorkbook(with_formula));
    const cell = edited.sheets
      .flatMap((entry) => entry.cells.flatMap((block) => block.cells))
      .find((candidate) => candidate.value.kind === "formula" && candidate.value.src === "=1+1");
    if (!cell) throw new Error("formula was not imported");
    cell.value = { kind: "literal", value: "=1+1" };
    expect(partNames(await toXlsxWorkbook(edited))).not.toContain("xl/charts/chart1.xml");
  });

  it("keeps images when an untracked snapshot changes only cell values", async () => {
    const imported = await fromXlsxWorkbook(await load(OPAQUE_PICTURE_SAMPLE));
    expect(partNames(await toXlsxWorkbook(edit_first_cell(imported, "changed")))).toContain(IMAGE);
  });

  it("fingerprints snapshots edited outside a store", async () => {
    const edited = edit_first_cell(
      await fromXlsxWorkbook(await load(OPAQUE_CHART_SAMPLE)),
      "edited outside",
    );
    for (const input of [edited, { exportSnapshot: () => edited }]) {
      const { warnings, onWarning: on_warning } = collectWarnings();
      const saved = await toXlsxWorkbook(input, { onWarning: on_warning });
      expect(dropped_targets(warnings)).toEqual([DRAWING]);
      expect(partNames(saved)).not.toContain("xl/charts/chart1.xml");
    }
  });

  it("reads a store-backed look-alike through the store, not its own snapshot", async () => {
    const store = SheetwriteStore.fromSnapshot(
      await fromXlsxWorkbook(await load(OPAQUE_CHART_SAMPLE)),
    );
    const edited = edit_first_cell(store.exportSnapshot(), "edited outside");
    const look_alike = {
      store,
      getActiveSheet: () => edited.workbook.activeSheet,
      exportSnapshot: () => edited,
    };
    const saved = await toXlsxWorkbook(look_alike);
    expect(partNames(saved)).toContain("xl/charts/chart1.xml");
    expect(partNames(saved).some((part) => partText(saved, part).includes("edited outside"))).toBe(
      false,
    );
    store.dispose();
  });

  it("drops graphs over maxPreservedBytes on import and on direct export instead of failing", async () => {
    const picture = await load(OPAQUE_PICTURE_SAMPLE);
    const over_limit = expect.objectContaining({
      part: DRAWING,
      message: expect.stringContaining("maxPreservedBytes"),
    });
    const imported = collectWarnings();
    const limited = await fromXlsxWorkbook(picture, {
      onWarning: imported.onWarning,
      resourceLimits: { maxPreservedBytes: 4096 },
    });
    expect(limited.workbook.xlsxSource?.graphs.map((graph) => graph.target)).toEqual([
      "docProps/core.xml",
    ]);
    expect(imported.warnings).toContainEqual(over_limit);

    const raised = await fromXlsxWorkbook(picture, {
      resourceLimits: { maxPreservedBytes: 1024 * 1024 * 1024 },
    });
    const reloaded = SheetwriteStore.fromSnapshot(JSON.parse(JSON.stringify(raised)));
    expect(partNames(await toXlsxWorkbook(reloaded))).toContain(IMAGE);
    reloaded.dispose();
    const exported = collectWarnings();
    const saved = await toXlsxWorkbook(raised, {
      onWarning: exported.onWarning,
      resourceLimits: { maxPreservedBytes: 4096 },
    });
    expect(partNames(saved)).not.toContain(IMAGE);
    expect(exported.warnings).toContainEqual(over_limit);
    expect(packageProblems(saved)).toEqual([]);
  });

  it("keeps a part over the default limit in a store, if the limit was raised to open it", async () => {
    const file = unzipSync(await load(OPAQUE_PICTURE_SAMPLE));
    const image = new Uint8Array(DEFAULT_XLSX_RESOURCE_LIMITS.maxPreservedBytes + 1);
    const limit = 4 * image.length;
    const opened = await fromXlsxWorkbook(zipSync({ ...file, [IMAGE]: image }, { level: 0 }), {
      resourceLimits: { maxInputBytes: limit, maxPreservedBytes: limit },
    });
    const store = SheetwriteStore.fromSnapshot(opened);
    const kept = store.exportSnapshot().workbook.xlsxSource?.parts.map((part) => part.name);
    expect(kept).toContain(IMAGE);
    store.dispose();
  });

  it("drops persisted graphs whose bytes or relationships were tampered with", async () => {
    const snapshot = await fromXlsxWorkbook(await load(OPAQUE_PICTURE_SAMPLE));
    const source = snapshot.workbook.xlsxSource;
    if (!source) throw new Error("picture.xlsx kept no graphs");
    const relationships_to =
      (target: string) =>
      (part: RetainedPart): RetainedPart => {
        const relationships = strToU8(
          `<Relationships xmlns="${PACKAGE_RELATIONSHIPS}"><Relationship Id="rId1" Type="${PACKAGE_RELATIONSHIPS}/image" Target="${target}"/></Relationships>`,
        );
        return {
          ...part,
          method: 8,
          crc32: Bun.hash.crc32(relationships),
          uncompressedSize: relationships.byteLength,
          data: Buffer.from(deflateSync(relationships)).toString("base64"),
        };
      };
    const tampered: [string, (part: RetainedPart) => RetainedPart][] = [
      [IMAGE, (part) => ({ ...part, crc32: (part.crc32 + 1) >>> 0 })],
      ["xl/drawings/_rels/drawing1.xml.rels", relationships_to("../worksheets/sheet1.xml")],
      ["xl/drawings/_rels/drawing1.xml.rels", relationships_to("../../../../escaped.xml")],
    ];
    for (const [name, tamper] of tampered) {
      const persisted: WorkbookSnapshot = JSON.parse(JSON.stringify(snapshot));
      persisted.workbook.xlsxSource = {
        ...source,
        parts: source.parts.map((part) => (part.name === name ? tamper(part) : part)),
      };
      const { warnings, onWarning: on_warning } = collectWarnings();
      const saved = await toXlsxWorkbook(persisted, { onWarning: on_warning });
      expect(dropped_targets(warnings)).toEqual([DRAWING]);
      expect(partNames(saved).some((part) => part.startsWith("xl/media/"))).toBe(false);
      expect(packageProblems(saved)).toEqual([]);
    }
  });

  it("escapes a retained part's content type in the package content types", async () => {
    const snapshot = await fromXlsxWorkbook(await load(OPAQUE_PICTURE_SAMPLE));
    const source = snapshot.workbook.xlsxSource;
    if (!source) throw new Error("picture.xlsx kept no graphs");
    const persisted: WorkbookSnapshot = JSON.parse(JSON.stringify(snapshot));
    persisted.workbook.xlsxSource = {
      ...source,
      parts: source.parts.map((part) =>
        part.name === DRAWING ? { ...part, contentType: "application/x-a&b" } : part,
      ),
    };

    const saved = await toXlsxWorkbook(persisted);
    expect(partText(saved, "[Content_Types].xml")).toContain(
      `<Override PartName="/${DRAWING}" ContentType="application/x-a&amp;b"/>`,
    );
    const reopened = await fromXlsxWorkbook(saved);
    expect(reopened.workbook.xlsxSource?.parts.find((part) => part.name === DRAWING)).toMatchObject(
      {
        contentType: "application/x-a&b",
      },
    );
  });

  it("keeps charts and images through a JSON persistence reload of a store", async () => {
    for (const [file, part] of [
      [OPAQUE_CHART_SAMPLE, "xl/charts/chart1.xml"],
      [OPAQUE_PICTURE_SAMPLE, IMAGE],
    ] as const) {
      const store = SheetwriteStore.fromSnapshot(await fromXlsxWorkbook(await load(file)));
      const persisted = JSON.parse(JSON.stringify(store.exportSnapshot())) as WorkbookSnapshot;
      store.dispose();
      const { warnings, onWarning: on_warning } = collectWarnings();
      const saved = await toXlsxWorkbook(SheetwriteStore.fromSnapshot(persisted), {
        onWarning: on_warning,
      });
      expect(partNames(saved)).toContain(part);
      expect(dropped_targets(warnings)).toEqual([]);
    }
  });

  it("rejects retained part names that could escape or overwrite the package", async () => {
    const snapshot = await fromXlsxWorkbook(await checked_fixture("preserve-SimpleMacro.xlsm"));
    const source = snapshot.workbook.xlsxSource;
    if (!source) throw new Error("SimpleMacro.xlsm kept no graphs");
    for (const name of ["../evil.bin", "/xl/vbaProject.bin", "xl/a?b.bin", "xl/a&quot;.bin"]) {
      const persisted: WorkbookSnapshot = JSON.parse(JSON.stringify(snapshot));
      persisted.workbook.xlsxSource = {
        ...source,
        parts: source.parts.map((part) =>
          part.name === "xl/vbaProject.bin" ? { ...part, name } : part,
        ),
      };
      expect(validateWorkbookSnapshot(persisted).ok).toBe(false);
    }
  });
});
