import { describe, expect, it } from "bun:test";

import type { PowerQueryCodec, SavedQuery } from "@sheetwrite/core";
import { unzipSync } from "fflate";

import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import { packageProblems } from "./raw-opc.js";
import {
  book,
  collectWarnings,
  editParts,
  fixture,
  partText,
  range,
  sheet,
} from "./workbook-fixtures.js";

/** The streams of a DataMashup item ([MS-QDEFF] 2.2): package parts, permissions, metadata, bindings. */
function mashup_streams(item: string): Uint8Array[] {
  const encoded = /<DataMashup[^>]*>([^<]*)<\/DataMashup>/u.exec(item)?.[1] ?? "";
  const binary = Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0));
  const view = new DataView(binary.buffer);
  const streams: Uint8Array[] = [];
  let offset = 4;
  while (offset < binary.length) {
    const length = view.getUint32(offset, true);
    streams.push(binary.subarray(offset + 4, offset + 4 + length));
    offset += 4 + length;
  }
  return streams;
}

// A codec with fixed M text: these tests cover packaging, not M translation.
const SECTION = "section Section1;\n\nshared Sales = let\n    Source = 1\nin\n    Source;\n";

const sales: SavedQuery = {
  id: "sales",
  name: "Sales",
  source: {
    kind: "host",
    sourceId: "feed",
    columns: [{ id: "region", name: "Region", type: "text" }],
  },
  steps: [],
  output: { table: "sales-table", tableName: "Sales", anchor: { sheet: "s1", row: 0, col: 0 } },
};

const power_query: PowerQueryCodec = {
  encode: (queries) => ({
    section: SECTION,
    members: queries.map((query) => query.name),
    losses: [{ query: "sales", step: null, code: "host-source" }],
  }),
  decode: (section) => {
    if (!section.startsWith("section Section1;")) throw new Error("not a section");
    const { output: _output, ...definition } = sales;
    return { queries: [definition], unsupported: [] };
  },
};

const snapshot = (queries: SavedQuery[] = [sales]) =>
  book(
    [
      sheet("s1", "Data", [["Region"], ["North"]], {
        rowCount: 3,
        tables: [
          {
            id: "sales-table",
            name: "Sales",
            range: range("s1", 0, 0, 1, 0),
            columns: [{ id: "region", name: "Region" }],
            headerRow: true,
            totalsRow: false,
          },
        ],
      }),
    ],
    queries.length ? { queries } : {},
  );

describe("Power Query packaging", () => {
  it("reports each M difference and binds the output table to a new connection", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const bytes = await backend.toXlsxWorkbook(snapshot(), {
      onWarning: on_warning,
      powerQuery: power_query,
    });
    expect(warnings).toContainEqual(
      expect.objectContaining({
        code: "query-loss",
        message: expect.stringContaining("host-source"),
      }),
    );
    expect(partText(bytes, "xl/tables/table1.xml")).toContain('tableType="queryTable"');
    expect(packageProblems(bytes)).toEqual([]);
  });

  it("binds a re-exported table to its kept connection without rewriting the kept parts", async () => {
    const first = await backend.toXlsxWorkbook(snapshot(), { powerQuery: power_query });
    const imported = await backend.fromXlsxWorkbook(first, { powerQuery: power_query });
    const second = await backend.toXlsxWorkbook(imported, { powerQuery: power_query });

    expect(imported.workbook.queries).toEqual([sales]);
    expect(unzipSync(second)["xl/connections.xml"]).toEqual(unzipSync(first)["xl/connections.xml"]);
    expect(partText(second, "xl/queryTables/queryTable1.xml")).toContain('connectionId="1"');
    expect(packageProblems(second)).toEqual([]);
  });

  it("reports every table a query fills in one warning per import", async () => {
    const costs: SavedQuery = {
      ...sales,
      id: "costs",
      name: "Costs",
      output: { table: "costs-table", tableName: "Costs", anchor: { sheet: "s1", row: 0, col: 2 } },
    };
    const table = (id: string, name: string, col: number) => ({
      id,
      name,
      range: range("s1", 0, col, 1, col),
      columns: [{ id: "region", name: "Region" }],
      headerRow: true,
      totalsRow: false,
    });
    const two_tables = book(
      [
        sheet(
          "s1",
          "Data",
          [
            ["Region", null, "Region"],
            ["North", null, "South"],
          ],
          {
            rowCount: 3,
            tables: [table("sales-table", "Sales", 0), table("costs-table", "Costs", 2)],
          },
        ),
      ],
      { queries: [sales, costs] },
    );
    const saved = await backend.toXlsxWorkbook(two_tables, { powerQuery: power_query });

    const { warnings, onWarning: on_warning } = collectWarnings();
    await backend.fromXlsxWorkbook(saved, { onWarning: on_warning, powerQuery: power_query });
    const query_warnings = warnings.filter((warning) => /quer/iu.test(warning.message));
    expect(query_warnings).toEqual([
      expect.objectContaining({ code: "unsupported-feature", sheet: "Data" }),
    ]);
    expect(query_warnings[0]?.message).toContain("Sales");
    expect(query_warnings[0]?.message).toContain("Costs");
  });

  it("adds the fill entries a 0.7 export's metadata lacks, keeping the rest of the kept query parts", async () => {
    const saved = await fixture("power-query-sheetwrite-0.7.xlsx");
    const imported = await backend.fromXlsxWorkbook(saved, { powerQuery: power_query });
    const again = await backend.toXlsxWorkbook(imported, { powerQuery: power_query });

    expect(packageProblems(again)).toEqual([]);
    const [parts, permissions, metadata, bindings] = mashup_streams(
      partText(saved, "customXml/item1.xml"),
    );
    const written = mashup_streams(partText(again, "customXml/item1.xml"));
    expect([written[0], written[1], written[3]]).toEqual([parts, permissions, bindings]);
    const added = new TextDecoder().decode(written[2]);
    expect(added).toContain('<Entry Type="FillObjectType" Value="sTable"/>');
    // Every entry of the old metadata stays as it was.
    for (const entry of new TextDecoder().decode(metadata).match(/<Entry [^>]*\/>/gu) ?? []) {
      expect(added).toContain(entry);
    }
    expect(unzipSync(again)["xl/connections.xml"]).toEqual(unzipSync(saved)["xl/connections.xml"]);
  });

  it("restores definitions from hidden metadata when no M parts were written", async () => {
    const values_only = await backend.toXlsxWorkbook(snapshot());
    expect((await backend.fromXlsxWorkbook(values_only)).workbook.queries).toEqual([sales]);
  });

  it("reads a UTF-16 DataMashup item and reports one that cannot be read", async () => {
    const item = `<?xml version="1.0" encoding="utf-16"?><DataMashup xmlns="http://schemas.microsoft.com/DataMashup">${btoa(String.fromCharCode(0, 0, 0, 0))}</DataMashup>`;
    const utf16 = new Uint8Array(2 + item.length * 2);
    utf16.set([0xff, 0xfe]);
    for (let index = 0; index < item.length; index++) utf16[2 + index * 2] = item.charCodeAt(index);
    const with_item = editParts(await backend.toXlsxWorkbook(snapshot([])), {
      "customXml/item9.xml": utf16,
      "xl/_rels/workbook.xml.rels": (xml) =>
        xml.replace(
          "</Relationships>",
          '<Relationship Id="rIdItem" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="../customXml/item9.xml"/></Relationships>',
        ),
    });

    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(with_item, {
      onWarning: on_warning,
      powerQuery: power_query,
    });
    expect(imported.workbook.queries).toBeUndefined();
    expect(warnings).toContainEqual(
      expect.objectContaining({
        code: "query-loss",
        message: expect.stringContaining("could not be read"),
      }),
    );
  });
});
