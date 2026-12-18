import { readFileSync, writeFileSync } from "node:fs";

import { captureExcel } from "./conformance/adapters/excel.js";
import { captureGoogle } from "./conformance/adapters/google.js";
import { recordCapture } from "./conformance/capture.js";
import { CLOSE_ULPS } from "./conformance/compare.js";
import { loadCorpus } from "./conformance/corpus.js";
import {
  EXCEL_WORKBOOK_NAME,
  excelDifferences,
  excelWorkbookChecks,
  readExcelWorkbook,
  resultText,
  writeExcelWorkbook,
  writePositionWorkbooks,
} from "./conformance/excel-workbook.js";
import { sha256 } from "./conformance/normalize.js";
import { runOffline } from "./conformance/offline.js";
import { captureLibreOfficeWorkbookRoundtrips } from "./conformance/roundtrip.js";
import type { OfflineConformanceResult } from "./conformance/types.js";

export { validateExcelCapture } from "./conformance/adapters/excel.js";
export type {
  GoogleCaptureDependencies,
  GoogleWorkbookManifest,
} from "./conformance/adapters/google.js";
export {
  captureGoogleWithDependencies,
  MAX_GOOGLE_ARRAY_ENVELOPE_CELLS,
  MAX_GOOGLE_CASES_PER_WORKBOOK,
} from "./conformance/adapters/google.js";
export { runSheetwriteCase } from "./conformance/adapters/sheetwrite.js";
export { checkSha256, recordCapture, verifyCaptureArtifacts } from "./conformance/capture.js";
export { compareResults, compareReviewedObservation } from "./conformance/compare.js";
export { loadCorpus } from "./conformance/corpus.js";
export {
  excelDifferences,
  readExcelWorkbook,
  writeExcelWorkbook,
} from "./conformance/excel-workbook.js";
export {
  generateConformanceEvidence,
  generatedConformanceEvidence,
  readFormulaInventory,
  supportedInventorySubjects,
  supportedNamesChecksum,
} from "./conformance/generate.js";
export { canonicalJson, sha256, sha256Bytes } from "./conformance/normalize.js";
export { runOffline } from "./conformance/offline.js";
export type {
  WorkbookRoundtripArtifact,
  WorkbookRoundtripChain,
  WorkbookRoundtripResaver,
} from "./conformance/roundtrip.js";
export {
  captureLibreOfficeWorkbookRoundtrips,
  createLibreOfficeResaver,
  runWorkbookRoundtrips,
  structuralDifferences,
  workbookFeatureState,
} from "./conformance/roundtrip.js";
export { validateCorpus, validateResult } from "./conformance/schema.js";
export type {
  CaptureArtifact,
  CaptureObservation,
  CaseTolerance,
  ConformanceCase,
  ConformanceCorpus,
  ConformanceManifest,
  ConformanceObservation,
  ConformanceProducer,
  ConformanceResult,
  EvidenceDescriptor,
  FormulaInventory,
  FormulaSubject,
  KnownDivergence,
  OfflineConformanceResult,
  ResultType,
  SemanticCategory,
} from "./conformance/types.js";

/** Sheetwrite against Excel's recorded results: identical, within a few units in the last place, different. */
export function excelAgreementSummary({
  excelAgreement: counts,
}: OfflineConformanceResult): string {
  return `Sheetwrite against Excel's recorded results: identical=${counts.identical} within ${counts.closeUlps} units in the last place=${counts.close} different=${counts.different}`;
}

export function compatibilityCheckSummary(
  result: OfflineConformanceResult,
  allowUnclaimed = false,
): string {
  if (result.status === "blocked") {
    const detail = `tests=${result.checked} reviewed app results=${result.reviewed} differing app results=${result.differences.length} missing app results=${result.deferred} unsupported tests=${result.unsupported.length}`;
    if (!allowUnclaimed) {
      throw new Error(
        `Compatibility release check BLOCKED: ${detail}; Sheetwrite's local checks passed, but Excel and Google Sheets compatibility is not claimed`,
      );
    }
    return `Compatibility local checks passed: ${detail}; Excel and Google Sheets compatibility remains unclaimed`;
  }
  return `Compatibility checks passed: tests=${result.checked} reviewed app results=${result.reviewed} unsupported tests=${result.unsupported.length}`;
}

const print = (line = "") => process.stdout.write(`${line}\n`);

/**
 * Write the workbook of every formula check for Excel to calculate, and one
 * workbook beside it for each check whose result depends on its sheet's position.
 */
async function write_excel_workbook(output: string): Promise<void> {
  const corpus = await loadCorpus();
  const {
    cases,
    positionDependent: position_dependent,
    refusedAtEntry: refused_at_entry,
  } = excelWorkbookChecks(corpus);
  const path = output || EXCEL_WORKBOOK_NAME;
  writeFileSync(path, await writeExcelWorkbook(corpus));
  print(`Wrote ${path}: ${cases.length} formula checks, one sheet each.`);
  const position_workbooks = await writePositionWorkbooks(corpus);
  position_workbooks.forEach((bytes, index) => {
    const position_path = path.replace(/(\.xlsx)?$/u, `-position-${index + 1}.xlsx`);
    writeFileSync(position_path, bytes);
    print(
      `Wrote ${position_path}: ${position_dependent[index]?.id}, whose result depends on its sheet being the first.`,
    );
  });
  if (refused_at_entry.length > 0) {
    print(
      `Left out ${refused_at_entry.length} checks whose formula Excel refuses at entry: ${refused_at_entry.map((entry) => entry.id).join(", ")}`,
    );
  }
}

/**
 * Record the results Excel saved in each file, one capture per file, and print
 * where they differ from Sheetwrite's.
 */
async function read_excel_workbooks(saved_paths: readonly string[]): Promise<void> {
  if (saved_paths.length === 0) {
    throw new Error("Usage: bun scripts/conformance.ts excel-read <saved.xlsx>...");
  }
  const corpus = await loadCorpus();
  const captures = saved_paths.map((saved_path) => {
    const capture = readExcelWorkbook(corpus, readFileSync(saved_path));
    const { artifact } = capture;
    print(`${saved_path}: ${artifact.producerVersion}, saved ${artifact.capturedAt}`);
    if (capture.saveTimeNote !== undefined) print(capture.saveTimeNote);
    print(`Recorded ${artifact.observations.length} results from Excel.`);
    if (capture.stale.length > 0) {
      print(
        `Not recorded, changed or gone from the test set since the file was written: ${capture.stale.join(", ")}`,
      );
    }
    return capture;
  });
  // Each file lists the applicable checks it does not hold; a check is
  // missing only when no file holds it.
  const missing = captures.reduce(
    (still_missing, capture) =>
      still_missing.filter((entry) => capture.missing.some((other) => other.id === entry.id)),
    captures[0]?.missing ?? [],
  );
  if (missing.length > 0) {
    print(`Not in the files, so not recorded: ${missing.map((entry) => entry.id).join(", ")}`);
  }

  const artifacts = captures.map((capture) => capture.artifact);
  const comparisons = await Promise.all(
    artifacts.map((artifact) => excelDifferences(corpus, artifact)),
  );
  const differences = comparisons.flatMap((comparison) => comparison.differences);
  const from_sheetwrite = differences.filter((entry) => entry.fromSheetwrite.length > 0);
  const from_expectation = differences.filter((entry) => entry.fromExpectation.length > 0);
  const count = (kind: "identical" | "close" | "different") =>
    comparisons.reduce((total, comparison) => total + comparison.agreement[kind], 0);
  print();
  print(
    `Against Excel's results, Sheetwrite's are identical on ${count("identical")} checks, within ${CLOSE_ULPS} units in the last place on ${count("close")}, and different on ${count("different")}.`,
  );
  print(
    `Sheetwrite differs from Excel, beyond each check's tolerance, on ${from_sheetwrite.length} checks.`,
  );
  print(`The generated expectation differs from Excel on ${from_expectation.length} checks.`);
  for (const { entry, excel, sheetwrite } of differences) {
    print();
    print(`${entry.id}  ${entry.formula ?? ""}`);
    if (entry.inputs?.length) {
      print(
        `  Inputs:      ${entry.inputs.map((input) => `${input.cell}=${JSON.stringify(input.value)}`).join(" ")}`,
      );
    }
    print(`  Expectation: ${resultText(entry.expected)}`);
    print(`  Sheetwrite:  ${resultText(sheetwrite)}`);
    print(`  Excel:       ${resultText(excel)}`);
  }
  print();
  for (const artifact of artifacts) print(`Capture: ${await recordCapture(artifact)}`);
  print(
    "Committing the captures publishes these results with the test set: the Evidence vault counts them and lists each check where Excel differs.",
  );
}

async function main(): Promise<void> {
  const command = process.argv[2] ?? "validate";
  if (command === "excel-workbook") {
    await write_excel_workbook(process.argv[3] ?? "");
    return;
  }
  if (command === "excel-read") {
    await read_excel_workbooks(process.argv.slice(3));
    return;
  }
  if (command === "roundtrip-libreoffice") {
    const artifact = await captureLibreOfficeWorkbookRoundtrips(process.argv[3]);
    console.log(
      `LibreOffice save-and-open checks: status=${artifact.status} checks=${artifact.chains.length} LibreOffice=${artifact.producerVersion}`,
    );
    if (artifact.status !== "pass") {
      throw new Error(
        `Workbook compatibility is PARTIAL: ${artifact.chains
          .filter((chain) => chain.status !== "pass")
          .map((chain) => `${chain.id} (${chain.differences.length} differences)`)
          .join(", ")}`,
      );
    }
    return;
  }
  const corpus = await loadCorpus(
    process.argv.slice(3).find((argument) => !argument.startsWith("--")),
  );
  if (command === "validate") {
    console.log(
      `Compatibility test set valid: version=${corpus.protocol} tests=${corpus.cases.length} file hash=${sha256(corpus)}`,
    );
    return;
  }
  if (command === "offline") {
    const result = await runOffline(corpus);
    console.log(excelAgreementSummary(result));
    console.log(compatibilityCheckSummary(result, process.argv.includes("--allow-unclaimed")));
    return;
  }
  if (command === "capture-excel") {
    console.log(await captureExcel(corpus));
    return;
  }
  if (command === "capture-google") {
    console.log(await captureGoogle(corpus));
    return;
  }
  throw new Error(`Unknown compatibility command: ${command}`);
}

if (import.meta.main) await main();
