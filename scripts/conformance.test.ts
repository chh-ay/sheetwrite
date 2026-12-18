import { describe, expect, it } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

import { formulaEntry } from "../packages/core/src/formula-syntax.js";
import { storeFunctions } from "../packages/core/src/functions/function-list.js";
import { initSheetwrite, SheetwriteStore } from "../packages/core/src/index.js";
import { createCodecContext } from "../packages/xlsx/src/resources.js";
import { writeZip } from "../packages/xlsx/src/zip.js";
import {
  type ConformanceCorpus,
  type ConformanceManifest,
  type ConformanceResult,
  canonicalJson,
  checkSha256,
  compareResults,
  compatibilityCheckSummary,
  excelDifferences,
  type FormulaInventory,
  generatedConformanceEvidence,
  loadCorpus,
  readExcelWorkbook,
  readFormulaInventory,
  runOffline,
  recordCapture,
  runSheetwriteCase,
  sha256,
  sha256Bytes,
  validateCorpus,
  validateExcelCapture,
  validateResult,
  verifyCaptureArtifacts,
  writeExcelWorkbook,
} from "./conformance.js";
import { excelWorkbookChecks, writePositionWorkbooks } from "./conformance/excel-workbook.js";
import { descendants, XlsxPackage } from "./excel-checks/ooxml.js";

const [{ manifest: CHECKED_MANIFEST }, CHECKED_INVENTORY, CORPUS] = await Promise.all([
  generatedConformanceEvidence(),
  readFormulaInventory(),
  loadCorpus(),
]);
const NO_ARTIFACTS = new Set<string>();

function clone(corpus: ConformanceCorpus): ConformanceCorpus {
  return structuredClone(corpus);
}

/** A result as Excel caches it in a formula cell, and the text `TEXT` gives for a number format. */
interface ExcelCell {
  readonly type: "" | "b" | "e" | "str";
  readonly value: string;
  readonly shows?: string;
}

/**
 * `written` as Excel saves it after calculating: each listed check's cell
 * holds its cached result, and the document properties name Excel and, unless
 * `modified` is null, the save time.
 */
async function save_as_excel(
  written: Uint8Array,
  corpus: ConformanceCorpus,
  cached: ReadonlyMap<string, ExcelCell>,
  modified: string | null = "2026-12-01T10:00:00Z",
): Promise<Uint8Array> {
  const pkg = new XlsxPackage(written);
  const parts = new Map(pkg.paths.map((path) => [path, pkg.text(path) ?? ""]));
  const cache = (sheet: string, cell: string, type: string, value: string) => {
    const path = pkg.sheetPath(sheet);
    if (path === undefined) throw new Error(`The workbook has no sheet ${sheet}`);
    const result = `${type ? ` t="${type}"` : ""}>$2<v>${value}</v></c>`;
    parts.set(
      path,
      (parts.get(path) ?? "").replace(
        new RegExp(`<c r="${cell}"([^>]*)>(<f[^<]*</f>)</c>`, "u"),
        `<c r="${cell}"$1${result}`,
      ),
    );
  };
  const index = pkg.cells("Checks");
  for (let row = 2; index.has(`A${row}`); row++) {
    const id = index.get(`A${row}`)?.value ?? "";
    const result = cached.get(id);
    const target = corpus.cases.find((entry) => entry.id === id)?.target;
    if (result === undefined || target === undefined) continue;
    cache(index.get(`B${row}`)?.value ?? "", target, result.type, result.value);
    if (result.shows !== undefined) cache("Checks", `G${row}`, "str", result.shows);
  }
  parts.set(
    "docProps/app.xml",
    '<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Microsoft Excel</Application><AppVersion>16.0300</AppVersion></Properties>',
  );
  parts.set(
    "docProps/core.xml",
    `<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dcterms="http://purl.org/dc/terms/">${modified === null ? "" : `<dcterms:modified>${modified}</dcterms:modified>`}</cp:coreProperties>`,
  );
  const encoder = new TextEncoder();
  return writeZip(
    [...parts].map(([name, text]) => ({ name, data: encoder.encode(text) })),
    createCodecContext("export"),
  );
}

/** ZIP central directory header signature (APPNOTE.TXT 4.3.12). */
const ZIP_CENTRAL_HEADER = 0x02014b50;

/** `bytes` with every ZIP entry's time set to 2026-12-01 10:00:00, as DOS date and time fields. */
function with_entry_times(bytes: Uint8Array): Uint8Array {
  const copy = bytes.slice();
  const view = new DataView(copy.buffer);
  const dos_date = ((2026 - 1980) << 9) | (12 << 5) | 1;
  const dos_time = 10 << 11;
  for (let offset = 0; offset + 4 <= copy.byteLength; offset++) {
    if (view.getUint32(offset, true) !== ZIP_CENTRAL_HEADER) continue;
    view.setUint16(offset + 12, dos_time, true);
    view.setUint16(offset + 14, dos_date, true);
  }
  return copy;
}

function expect_issue(issues: readonly string[], text: string): void {
  expect(issues).toContainEqual(expect.stringContaining(text));
}

function validate_corpus_checked(
  corpus: ConformanceCorpus,
  verified_artifacts: ReadonlySet<string> = NO_ARTIFACTS,
  manifest: ConformanceManifest = CHECKED_MANIFEST,
  inventory: FormulaInventory = CHECKED_INVENTORY,
): string[] {
  return validateCorpus(corpus, manifest, inventory, verified_artifacts);
}

describe("neutral conformance corpus", () => {
  it("rejects formula padding and proves the direct category result path", async () => {
    const corpus = clone(CORPUS);
    const direct = corpus.cases.find(
      (entry) =>
        entry.id === "formula.function.abs.empty.1" && entry.formula?.includes("ABS(C1)=0"),
    );
    const alternate = corpus.cases.find((entry) => entry.id === "formula.function.abs.empty.2");
    expect(direct).toBeDefined();
    expect(alternate).toBeDefined();

    const missing_consumption = clone(corpus);
    const missing = missing_consumption.cases.find((entry) => entry.id === direct!.id)!;
    missing.formula = missing.formula!.replace("ABS(C1)=0", "ABS(0)=0");
    expect_issue(validate_corpus_checked(missing_consumption), "category input is not consumed");

    const duplicate = clone(corpus);
    const duplicate_alternate = duplicate.cases.find((entry) => entry.id === alternate!.id)!;
    duplicate_alternate.formula = direct!.formula;
    expect_issue(
      validate_corpus_checked(duplicate),
      "duplicate canonical subject/category formula",
    );

    expect(compareResults(direct!.expected, await runSheetwriteCase(direct!))).toEqual([]);
    const wrong_result_path = structuredClone(direct!);
    wrong_result_path.formula = wrong_result_path.formula!.replace("ABS(C1)=0", "ABS(C1)=1");
    expect(
      compareResults(wrong_result_path.expected, await runSheetwriteCase(wrong_result_path)),
    ).not.toEqual([]);
    const representative_subjects = new Map<string, (typeof corpus.cases)[number]>();
    for (const entry of corpus.cases) {
      if (
        entry.category === "normal" &&
        entry.localCanary !== true &&
        entry.subject &&
        !representative_subjects.has(`${entry.subject.kind}:${entry.subject.name}`)
      ) {
        representative_subjects.set(`${entry.subject.kind}:${entry.subject.name}`, entry);
      }
    }
    expect(representative_subjects.size).toBe(
      CHECKED_INVENTORY.functions.length + CHECKED_INVENTORY.operators.length,
    );
    const false_passes: string[] = [];
    for (const entry of representative_subjects.values()) {
      const altered = structuredClone(entry);
      altered.formula =
        entry.subject!.kind === "function"
          ? altered.formula!.replace(
              `${entry.subject!.name}(`,
              entry.subject!.name === "NA" ? "TRUE(" : "NA(",
            )
          : "=NA()";
      if (compareResults(altered.expected, await runSheetwriteCase(altered)).length === 0) {
        false_passes.push(entry.id);
      }
    }
    expect(false_passes).toEqual([]);
  });

  it("rejects missing producer versions, artifact checksums, and secret-like content", async () => {
    const corpus = clone(CORPUS);
    const observation = clone(corpus);
    observation.cases[0]!.observations.push({
      producer: "excel-web",
      producerVersion: "",
      capturedAt: "2026-07-22T00:00:00.000Z",
      status: "reviewed",
      result: { type: "number", value: 2 },
    });
    const observation_issues = validate_corpus_checked(observation);
    expect_issue(observation_issues, "producerVersion");
    expect_issue(observation_issues, "artifactSha256");

    const secret = clone(corpus) as ConformanceCorpus & { clientSecret?: string };
    secret.clientSecret = "not-committable";
    expect_issue(validate_corpus_checked(secret), "secret-like field name");
  });

  it("binds reviewed observations to exact immutable capture bytes", async () => {
    // Without the committed captures' observations, which this directory does not hold.
    const corpus = clone(CORPUS);
    corpus.cases = corpus.cases.map((entry) => ({ ...entry, observations: [] }));
    const captured_at = "2026-07-22T00:00:00.000Z";
    const artifact = {
      protocol: 1,
      producer: "excel-web",
      producerVersion: "16.0.19029.20136",
      capturedAt: captured_at,
      observations: [{ caseId: corpus.cases[0]!.id, result: corpus.cases[0]!.expected }],
    };
    const bytes = new TextEncoder().encode(`${canonicalJson(artifact)}\n`);
    const hash = sha256Bytes(bytes);
    corpus.cases[0]!.observations.push({
      producer: "excel-web",
      producerVersion: artifact.producerVersion,
      capturedAt: captured_at,
      status: "reviewed",
      result: corpus.cases[0]!.expected,
      artifactSha256: hash,
    });
    expect_issue(validate_corpus_checked(corpus), "no verified immutable capture binding");

    const directory = await mkdtemp(join(tmpdir(), "sheetwrite-capture-"));
    try {
      await writeFile(join(directory, `${hash}.json`), bytes);
      const verified = await verifyCaptureArtifacts(corpus, directory);
      expect(verified.issues).toEqual([]);
      const verified_issues = validate_corpus_checked(corpus, verified.verified);
      // Reviewed observations bound to a capture are evidence beside the
      // generated checks, not a change to them.
      expect(verified_issues).toEqual([]);

      // Different bytes stored under the bound hash name are not verified.
      const tampered = new TextEncoder().encode(
        `${canonicalJson({ ...artifact, producerVersion: "16.0.0.0" })}\n`,
      );
      await writeFile(join(directory, `${hash}.json`), tampered);
      const forged = await verifyCaptureArtifacts(corpus, directory);
      expect(forged.issues.length).toBeGreaterThan(0);
      expect(forged.verified.size).toBe(0);
      await writeFile(join(directory, `${hash}.json`), bytes);

      corpus.cases[0]!.observations[0]!.result = { type: "number", value: 3 };
      const drifted = await verifyCaptureArtifacts(corpus, directory);
      expect_issue(drifted.issues, "does not bind reviewed observation");
    } finally {
      await rm(directory, { recursive: true, force: true });
    }
  });

  it("rejects fake producer observations, checksum and denominator drift", async () => {
    const corpus = clone(CORPUS);
    const altered = clone(corpus);
    altered.cases[0]!.expected = { type: "number", value: 3 };
    const forged_manifest = structuredClone(CHECKED_MANIFEST);
    forged_manifest.corpusSha256 = sha256(altered);
    forged_manifest.caseSha256[0] = sha256(altered.cases[0]!);
    const altered_issues = validate_corpus_checked(altered, NO_ARTIFACTS, forged_manifest);
    expect_issue(altered_issues, "deterministic generator output drift");
    expect_issue(altered_issues, "deterministic generator binding drift");

    const checksum_drift = structuredClone(CHECKED_MANIFEST);
    checksum_drift.caseSha256[0] = "0".repeat(64);
    expect_issue(
      validate_corpus_checked(corpus, NO_ARTIFACTS, checksum_drift),
      "altered record or unstable checksum",
    );

    const fake = clone(corpus);
    const fake_hash = "a".repeat(64);
    fake.cases[0]!.source.authorship = "producer-observation";
    fake.cases[0]!.evidence = {
      kind: "pinned-observation",
      basis: "producer-observation",
      oracle: "Unverified local claim",
    };
    fake.cases[0]!.observations.push({
      producer: "sheetwrite",
      producerVersion: "local",
      capturedAt: "2026-07-22T00:00:00.000Z",
      status: "reviewed",
      result: fake.cases[0]!.expected,
      artifactSha256: fake_hash,
    });
    expect_issue(
      validate_corpus_checked(fake, new Set([fake_hash])),
      "requires a verified reviewed external capture",
    );

    const denominator_drift = structuredClone(CHECKED_MANIFEST);
    Object.assign(denominator_drift.minimums, { formula: 4999 });
    Object.assign(denominator_drift.counts, { mutation: 249 });
    const denominator_issues = validate_corpus_checked(corpus, NO_ARTIFACTS, denominator_drift);
    expect_issue(denominator_issues, "required denominator is 5000");
    expect_issue(denominator_issues, "counts.mutation: denominator drift");
  });
});

describe("captures and the offline run", () => {
  it("reports type, error, tolerance, spill shape, formula, and displayed-text differences", () => {
    const fields = (differences: readonly string[]) =>
      differences.map((difference) => difference.slice(0, difference.indexOf(":"))).sort();
    const tolerant = {
      type: "number",
      value: 1,
      tolerance: { kind: "absolute", value: 0.01 },
    } as const;
    const array = {
      type: "array",
      value: [[1, 2]],
      rows: 1,
      columns: 2,
      formula: "=A1:B1",
    } as const;
    const text = { type: "string", value: "2", displayedText: "2.00" } as const;

    // Equal results, and a number inside its tolerance, have no differences.
    for (const [expected, received] of [
      [
        { type: "error", error: "#N/A" },
        { type: "error", error: "#N/A" },
      ],
      [tolerant, { type: "number", value: 1.005 }],
      [array, structuredClone(array)],
      [text, { ...text }],
    ] as const) {
      expect(compareResults(expected, received)).toEqual([]);
    }

    expect(
      fields(compareResults({ type: "number", value: 2 }, { type: "string", value: "2" })),
    ).toEqual(["type"]);
    expect(
      fields(compareResults({ type: "error", error: "#N/A" }, { type: "error", error: "#REF!" })),
    ).toEqual(["error"]);
    expect(fields(compareResults(tolerant, { type: "number", value: 1.02 }))).toEqual(["value"]);
    expect(
      fields(
        compareResults(array, {
          type: "array",
          value: [[1], [2]],
          rows: 2,
          columns: 1,
          formula: "=A1:A2",
        }),
      ),
    ).toEqual(["columns", "formula", "rows", "value"]);
    expect(fields(compareResults(text, { ...text, displayedText: "2" }))).toEqual([
      "displayedText",
    ]);
  });

  it("counts ULPs across zero within 64 bits", () => {
    const ulps = (value: number) =>
      ({ type: "number", value: 0, tolerance: { kind: "ulp", value } }) as const;

    expect(compareResults(ulps(0), { type: "number", value: -0 })).toEqual([]);
    expect(compareResults(ulps(1), { type: "number", value: -Number.MIN_VALUE })).toEqual([]);
    expect(compareResults(ulps(1), { type: "number", value: Number.MIN_VALUE })).toEqual([]);
    expect(compareResults(ulps(1), { type: "number", value: -2 * Number.MIN_VALUE })).not.toEqual(
      [],
    );
    expect(
      compareResults(
        { type: "number", value: -Number.MIN_VALUE, tolerance: { kind: "ulp", value: 2 } },
        { type: "number", value: Number.MIN_VALUE },
      ),
    ).toEqual([]);
  });

  it("rejects incomplete or drifted Excel Office Script captures", async () => {
    const corpus = clone(CORPUS);
    const capture = {
      protocol: 1,
      producer: "excel-web",
      producerVersion: "16.0.19029.20136",
      capturedAt: "2026-07-22T00:00:00.000Z",
      scriptSha256: "runner-sha",
      calculation: "fullRebuild",
      observations: corpus.cases
        .filter((entry) => entry.kind === "formula")
        .map((entry) => ({ caseId: entry.id, result: entry.expected })),
    };
    expect(validateExcelCapture(capture, corpus, capture.producerVersion, "runner-sha")).toEqual(
      [],
    );
    capture.scriptSha256 = "drifted";
    capture.observations.pop();
    const issues = validateExcelCapture(capture, corpus, capture.producerVersion, "runner-sha");
    expect_issue(issues, "runner drift");
    expect_issue(issues, "missing, extra, or reordered");
  });

  it("records the results Excel saved in the formula-check workbook, and refuses one it did not calculate", async () => {
    const excel_cached = new Map<string, ExcelCell>([
      ["canary.arithmetic.1-plus-1", { type: "", value: "2" }],
      ["canary.date.serial-60", { type: "", value: "60", shows: "1900-02-29" }],
      ["canary.lookup.not-found", { type: "e", value: "#N/A" }],
      ["formula.function.info.normal.1", { type: "b", value: "0" }],
    ]);
    const corpus = clone(CORPUS);
    corpus.cases = corpus.cases.filter((entry) => excel_cached.has(entry.id));
    const written = await writeExcelWorkbook(corpus);
    expect(() => readExcelWorkbook(corpus, written)).toThrow("not Excel");

    const saved = await save_as_excel(written, corpus, excel_cached);
    const { artifact, stale, missing } = readExcelWorkbook(corpus, saved);
    expect(artifact).toMatchObject({
      producer: "excel-desktop",
      producerVersion: "Microsoft Excel 16.0300",
      capturedAt: "2026-12-01T10:00:00.000Z",
    });
    const bound = (id: string, result: ConformanceResult) => {
      const entry = corpus.cases.find((candidate) => candidate.id === id);
      if (entry === undefined) throw new Error(`No check ${id}`);
      return { caseId: id, result, checkSha256: checkSha256(entry) };
    };
    expect(artifact.observations).toEqual([
      bound("canary.arithmetic.1-plus-1", { type: "number", value: 2 }),
      bound("canary.date.serial-60", { type: "number", value: 60, displayedText: "1900-02-29" }),
      bound("canary.lookup.not-found", { type: "error", error: "#N/A" }),
      bound("formula.function.info.normal.1", { type: "boolean", value: false }),
    ]);
    expect([stale, missing]).toEqual([[], []]);
    const { differences } = await excelDifferences(corpus, artifact);
    expect(differences.map((difference) => difference.entry.id)).toEqual([
      "formula.function.info.normal.1",
    ]);

    // A check whose formula changed after the file was written is not recorded.
    const changed = clone(corpus);
    changed.cases = changed.cases.map((entry) =>
      entry.id === "canary.arithmetic.1-plus-1" ? { ...entry, formula: "=1+2" } : entry,
    );
    expect(readExcelWorkbook(changed, saved).stale).toEqual(["canary.arithmetic.1-plus-1"]);

    // Without the document's save time, the newest ZIP entry time stands in, and says so.
    const undated = await save_as_excel(written, corpus, excel_cached, null);
    expect(() => readExcelWorkbook(corpus, undated)).toThrow("records no save time");
    const zip_dated = readExcelWorkbook(corpus, with_entry_times(undated));
    expect(zip_dated.artifact.capturedAt).toBe("2026-12-01T10:00:00.000Z");
    expect(zip_dated.saveTimeNote).toContain("ZIP entries");

    const uncalculated = new Map(excel_cached);
    uncalculated.delete("canary.lookup.not-found");
    const saved_early = await save_as_excel(written, corpus, uncalculated);
    expect(() => readExcelWorkbook(corpus, saved_early)).toThrow("before Excel calculated");
  });

  it("publishes the results of committed captures while their checks are unchanged", async () => {
    const check = (id: string) => {
      const entry = CORPUS.cases.find((candidate) => candidate.id === id);
      if (entry === undefined) throw new Error(`No check ${id}`);
      return entry;
    };
    const matching = check("canary.if.lazy-error-branch");
    const differing = check("canary.arithmetic.1-plus-1");
    const close = check("canary.date.serial-60");
    const changed = check("canary.lookup.not-found");
    const artifact = {
      protocol: 1 as const,
      producer: "excel-desktop" as const,
      producerVersion: "Microsoft Excel 16.0300",
      capturedAt: "2026-12-01T10:00:00.000Z",
      observations: [
        { caseId: matching.id, result: matching.expected, checkSha256: checkSha256(matching) },
        {
          caseId: differing.id,
          result: { type: "number" as const, value: 3 },
          checkSha256: checkSha256(differing),
        },
        {
          caseId: close.id,
          result: { type: "number" as const, value: 60 + 2 ** -47, displayedText: "1900-02-29" },
          checkSha256: checkSha256(close),
        },
        { caseId: changed.id, result: changed.expected, checkSha256: "0".repeat(64) },
      ],
    };
    const directory = await mkdtemp(join(tmpdir(), "sheetwrite-captures-"));
    try {
      const path = await recordCapture(artifact, directory);
      const published = await loadCorpus(undefined, { captures: directory });
      const observations = (id: string) =>
        published.cases.find((entry) => entry.id === id)?.observations;
      expect(observations(matching.id)).toEqual([
        {
          producer: "excel-desktop",
          producerVersion: artifact.producerVersion,
          capturedAt: artifact.capturedAt,
          status: "reviewed",
          result: matching.expected,
          artifactSha256: basename(path, ".json"),
        },
      ]);
      expect(observations(changed.id)).toEqual([]);

      const result = await runOffline(published, { captures: directory });
      expect(result.reviewed).toBe(3);
      expect(result.differences).toEqual([
        `${differing.id} excel-desktop: value: expected 2, received 3`,
        `${close.id} excel-desktop: value: expected 60, received ${60 + 2 ** -47}`,
      ]);
      expect(result.excelAgreement).toEqual({ identical: 1, close: 1, different: 1, closeUlps: 4 });
      expect(result.status).toBe("blocked");
    } finally {
      await rm(directory, { recursive: true, force: true });
    }
  });

  it("rejects an array result whose matrix does not match its shape", () => {
    const issues_of = (value: unknown) => {
      const issues: string[] = [];
      validateResult(value, "result", issues);
      return issues;
    };

    expect(issues_of({ type: "array", value: [[1, 2]], rows: 1, columns: 2 })).toEqual([]);
    expect(issues_of({ type: "array", value: [[1]], rows: 1, columns: 2 })).not.toEqual([]);
    expect(issues_of({ type: "array", value: [[1, 2], [3]], rows: 2, columns: 2 })).not.toEqual([]);
    expect(issues_of({ type: "array", value: [[1, 2]], rows: 2, columns: 2 })).not.toEqual([]);
  });

  it("reports every engine error as an error result", async () => {
    const corpus = clone(CORPUS);
    const template = corpus.cases.find(
      (entry) => entry.kind === "formula" && !entry.unsupported && !entry.calculation,
    );
    if (!template) throw new Error("The corpus has no plain formula case");
    const run = (formula: string) =>
      runSheetwriteCase({ ...structuredClone(template), inputs: [], formula, target: "A1" });

    // A circular reference shows 0, as in Excel.
    expect(await run("=A1")).toMatchObject({ type: "number", value: 0 });
    expect(await run("=NOSUCHFUNCTION(1)")).toMatchObject({ type: "error", error: "#NAME?" });
    expect(await run('="#literal"')).toMatchObject({ type: "string", value: "#literal" });
    // VALUETOTEXT(1/0) gives this text, which is not the error.
    expect(await run('="#DIV/0!"')).toMatchObject({ type: "string", value: "#DIV/0!" });
  });

  it("runs every supported case and reports the release check as blocked", async () => {
    const corpus = clone(CORPUS);
    const result = await runOffline(corpus);
    const unsupported = corpus.cases.filter((entry) => entry.unsupported === true);
    expect(result.checked).toBe(corpus.cases.length);
    expect(result.localCanaries).toBe(corpus.cases.filter((entry) => entry.localCanary).length);
    expect(result.unsupported).toEqual(unsupported.map((entry) => entry.id));
    expect(result.deferred).toBe(
      corpus.cases.filter(
        (entry) =>
          entry.unsupported !== true &&
          !entry.observations.some((observation) => observation.status === "reviewed"),
      ).length,
    );
    expect(result.status).toBe("blocked");
    expect(() => compatibilityCheckSummary(result)).toThrow("Compatibility release check BLOCKED");
    expect(compatibilityCheckSummary(result, true)).toContain(
      "Excel and Google Sheets compatibility remains unclaimed",
    );
  });
});

describe("the Excel workbook", () => {
  it("holds only formulas Excel accepts at entry, and leaves out every check it refuses", async () => {
    await initSheetwrite();
    const store = new SheetwriteStore({
      activeSheet: "s",
      sheets: [
        {
          id: "s",
          name: "S",
          rowCount: 1,
          columns: [{ key: "a", header: "", width: 100, type: "text" }],
        },
      ],
    });
    const functions = new Map((await storeFunctions(store)).map((fn) => [fn.name, fn]));
    // Excel removes a formula it refuses at entry from a workbook it opens,
    // and repairs the file. Sheetwrite's formula bar refuses the same ones.
    const refused = (entry: { formula?: string }) =>
      typeof formulaEntry(entry.formula ?? "", functions) !== "string";
    const {
      cases,
      positionDependent: position_dependent,
      refusedAtEntry: refused_at_entry,
    } = excelWorkbookChecks(CORPUS);
    const held = [...cases, ...position_dependent];
    expect(held.filter(refused).map((entry) => entry.id)).toEqual([]);
    expect(refused_at_entry.filter((entry) => !refused(entry)).map((entry) => entry.id)).toEqual(
      [],
    );
    expect(refused_at_entry.length).toBeGreaterThan(0);
  });

  it("gives each SHEET check a workbook with its sheet first, and records its result", async () => {
    const corpus = clone(CORPUS);
    corpus.cases = corpus.cases.filter((entry) => entry.id.startsWith("formula.function.sheet."));
    const { positionDependent: position_dependent } = excelWorkbookChecks(corpus);
    const written = await writePositionWorkbooks(corpus);
    expect(written).toHaveLength(position_dependent.length);
    const recorded = await Promise.all(
      written.map(async (bytes, index) => {
        const entry = position_dependent[index];
        if (entry === undefined) throw new Error(`No position-dependent check ${index}`);
        const sheets = descendants(new XlsxPackage(bytes).xml("xl/workbook.xml"), "sheet");
        expect(sheets[0]?.attributes.name).toBe("Case0001");
        const saved = await save_as_excel(
          bytes,
          corpus,
          new Map([[entry.id, { type: "b", value: "1" }]]),
        );
        return readExcelWorkbook(corpus, saved).artifact.observations.map(
          (observation) => observation.caseId,
        );
      }),
    );
    expect(recorded).toEqual(position_dependent.map((entry) => [entry.id]));
  });
});
