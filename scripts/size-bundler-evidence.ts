import { join, resolve } from "node:path";

import {
  boolean,
  checkEvidence,
  evidenceError,
  list,
  literal,
  number,
  object,
  oneOf,
  refine,
  SHA256,
  type Shape,
  text,
} from "../bench/src/evidence-schema.js";
import { readJson } from "./script-io.js";
import { runCommand } from "./size-install.js";
import {
  type AssetReport,
  type AttributionFindings,
  BUNDLER_SOURCE_MAP_MODE,
  type BundlerAsset,
  type BundlerEntryAttribution,
  type BundlerEvidence,
  bundlerEvidenceRoot,
  type BundlerModuleAttribution,
  SIZE_PROTOCOL_VERSION,
} from "./size-report.js";

const required_bundler_roles: Record<BundlerEvidence["bundler"], readonly string[]> = {
  vite: [
    "core-initial",
    "react-initial",
    "vue-initial",
    "svelte-initial",
    "shell-initial",
    "worker-async",
    "xlsx-async",
    "charts-async",
    "queries-async",
    "chrome-async",
    "engine-families-async",
  ],
  webpack: ["core-initial", "worker-async", "chrome-async", "engine-families-async"],
  next: ["core-initial", "engine-families-async"],
};
/** Lazily loaded roles; an asset that also belongs to an initial entry defeats the split. */
const ASYNC_ROLES: Readonly<Record<string, true>> = {
  "worker-async": true,
  "xlsx-async": true,
  "charts-async": true,
  "queries-async": true,
  "chrome-async": true,
  "engine-families-async": true,
};
const ATTRIBUTION_METHOD = "source-map-generated-spans-with-explicit-opaque-assets-v2";
const COMPARABLE_ENTRY = "core-first-paint";
/**
 * Modules only `@sheetwrite/core/sync` reaches. `sync-protocol` is left out: the root's
 * persistence adapters share its limits.
 */
const SYNC_ENTRY_MODULES = ["sync-entry", "sync", "sync-queue", "collaboration", "rebase"];
const SYNC_ENTRY_MODULE_PATTERN = new RegExp(
  `(?:^|/)(?:dist|src)/(?:${SYNC_ENTRY_MODULES.join("|")})\\.(?:js|ts)$`,
);

const INITIAL_ROLES: Readonly<Record<string, true>> = {
  "core-initial": true,
  "react-initial": true,
  "vue-initial": true,
  "svelte-initial": true,
  "shell-initial": true,
};
const OWNER = refine(text(), (owner) => owner !== "unclassified", "must not be unclassified");
const GENERATED_BYTES = number({ min: 1, integer: true });
/** Built on first use: `size-report.ts`, which owns the protocol version, imports this module. */
const bundler_evidence_shape = (): Shape =>
  object({
    schemaVersion: literal(SIZE_PROTOCOL_VERSION),
    bundler: oneOf(["next", "vite", "webpack"]),
    version: text(),
    assets: list(
      object({
        path: text(),
        kind: oneOf(["javascript", "css", "wasm"]),
        owner: OWNER,
        roles: list(text(), { nonEmpty: true }),
      }),
      { uniqueBy: (asset: BundlerAsset) => asset.path },
    ),
    provenance: object({
      buildMode: text(),
      minified: boolean(),
      minifier: object({ name: text(), version: text() }),
      externals: list(text(), { uniqueBy: (external: string) => external }),
      target: text(),
      sourceMaps: literal(BUNDLER_SOURCE_MAP_MODE),
      attributionMethod: literal(ATTRIBUTION_METHOD),
    }),
    attribution: list(
      object({
        name: text(),
        entry: text(),
        eagerImports: list(text(), { nonEmpty: true }),
        assets: list(object({ path: text(), sha256: SHA256 }), {
          nonEmpty: true,
          uniqueBy: (asset: { path: string }) => asset.path,
        }),
        generatedBytes: GENERATED_BYTES,
        modules: list(
          object({
            id: text(),
            owner: OWNER,
            attribution: oneOf(["source-map", "opaque-asset"]),
            rawBytes: GENERATED_BYTES,
            gzipBytes: GENERATED_BYTES,
            brotliBytes: GENERATED_BYTES,
          }),
          { nonEmpty: true, uniqueBy: (module: BundlerModuleAttribution) => module.id },
        ),
      }),
      { nonEmpty: true, uniqueBy: (entry: BundlerEntryAttribution) => entry.name },
    ),
  });

/** Checks one bundler's evidence file and returns it with its lists in canonical order. */
export function validateBundlerEvidence(
  value: unknown,
  file = "bundler evidence",
): BundlerEvidence {
  checkEvidence<BundlerEvidence>(bundler_evidence_shape(), value, file);
  const { bundler } = value;
  const assets = value.assets.map((asset) => ({
    ...asset,
    roles: [...new Set(asset.roles)].sort(),
  }));
  for (const role of required_bundler_roles[bundler]) {
    if (!assets.some((asset) => asset.roles.includes(role))) {
      throw evidenceError(file, "assets", `missing required ${role} asset ownership`);
    }
  }
  if (!assets.some((asset) => asset.kind === "wasm")) {
    throw evidenceError(file, "assets", "missing a required WASM asset");
  }
  for (const [index, asset] of assets.entries()) {
    if (
      asset.roles.some((role) => ASYNC_ROLES[role] === true) &&
      asset.roles.some((role) => INITIAL_ROLES[role] === true)
    ) {
      throw evidenceError(file, `assets[${index}]`, "async asset leaked into an initial entry");
    }
  }

  const asset_by_path = new Map(assets.map((asset) => [asset.path, asset]));
  for (const [entry_index, entry] of value.attribution.entries()) {
    const field = `attribution[${entry_index}]`;
    for (const [asset_index, { path }] of entry.assets.entries()) {
      if (asset_by_path.get(path)?.kind !== "javascript") {
        throw evidenceError(
          file,
          `${field}.assets[${asset_index}].path`,
          "must be a JavaScript asset of the evidence",
        );
      }
    }
    for (const [module_index, module] of entry.modules.entries()) {
      const opaque_identity =
        module.owner === `${bundler}:opaque-framework` &&
        module.id.startsWith(`${bundler}:opaque/`);
      if ((module.attribution === "opaque-asset") !== opaque_identity) {
        throw evidenceError(
          file,
          `${field}.modules[${module_index}]`,
          `opaque-asset attribution must name ${bundler}:opaque-framework and a ${bundler}:opaque/ id`,
        );
      }
    }
    const attributed_bytes = entry.modules.reduce((sum, module) => sum + module.rawBytes, 0);
    if (attributed_bytes !== entry.generatedBytes) {
      throw evidenceError(
        file,
        `${field}.generatedBytes`,
        `must equal the module bytes ${attributed_bytes}`,
      );
    }
  }
  if (!value.attribution.some((entry) => entry.name === COMPARABLE_ENTRY)) {
    throw evidenceError(file, "attribution", `missing ${COMPARABLE_ENTRY} module attribution`);
  }
  return {
    schemaVersion: SIZE_PROTOCOL_VERSION,
    bundler,
    version: value.version,
    assets,
    provenance: { ...value.provenance, externals: [...value.provenance.externals].sort() },
    attribution: value.attribution.map((entry) => ({
      ...entry,
      eagerImports: [...new Set(entry.eagerImports)].sort(),
      assets: [...entry.assets].sort((left, right) => left.path.localeCompare(right.path)),
      modules: [...entry.modules].sort((left, right) => left.id.localeCompare(right.id)),
    })),
  };
}

export function validateComparableAttribution(evidence: readonly BundlerEvidence[]): void {
  const by_bundler = new Map(evidence.map((entry) => [entry.bundler, entry]));
  const next = by_bundler.get("next");
  const vite = by_bundler.get("vite");
  if (next === undefined || vite === undefined) {
    throw new Error("Comparable attribution requires both Next.js and Vite evidence");
  }
  for (const entry of [next, vite]) {
    if (
      entry.provenance.buildMode !== "production" ||
      entry.provenance.minified !== true ||
      entry.provenance.target !== "browser" ||
      entry.provenance.sourceMaps !== BUNDLER_SOURCE_MAP_MODE ||
      entry.provenance.attributionMethod !== ATTRIBUTION_METHOD
    ) {
      throw new Error(`${entry.bundler} attribution is not a minified production browser build`);
    }
  }
  for (const field of [
    "buildMode",
    "minified",
    "target",
    "sourceMaps",
    "attributionMethod",
  ] as const) {
    if (next.provenance[field] !== vite.provenance[field]) {
      throw new Error(`Next.js and Vite attribution differ in ${field}`);
    }
  }
  if (JSON.stringify(next.provenance.externals) !== JSON.stringify(vite.provenance.externals)) {
    throw new Error("Next.js and Vite attribution use incomparable externals");
  }
  const next_entry = next.attribution.find((entry) => entry.name === COMPARABLE_ENTRY);
  const vite_entry = vite.attribution.find((entry) => entry.name === COMPARABLE_ENTRY);
  if (next_entry === undefined || vite_entry === undefined) {
    throw new Error(`Comparable attribution is missing ${COMPARABLE_ENTRY}`);
  }
  if (JSON.stringify(next_entry.eagerImports) !== JSON.stringify(vite_entry.eagerImports)) {
    throw new Error("Next.js and Vite first-paint eager imports differ");
  }
}
export function buildAttributionFindings(
  evidence: readonly BundlerEvidence[],
): AttributionFindings {
  validateComparableAttribution(evidence);
  const comparable = (bundler: "next" | "vite") => {
    const owner = evidence.find((entry) => entry.bundler === bundler);
    const entry = owner?.attribution.find((candidate) => candidate.name === COMPARABLE_ENTRY);
    if (owner === undefined || entry === undefined) {
      throw new Error(`Missing ${bundler} ${COMPARABLE_ENTRY} attribution`);
    }
    return { owner, entry };
  };
  const next = comparable("next");
  const vite = comparable("vite");
  const pairs = [next, vite] as const;
  const first_paint = pairs.map(({ owner, entry }) => ({
    bundler: owner.bundler as "next" | "vite",
    generatedBytes: entry.generatedBytes,
    sheetwriteRawBytes: entry.modules
      .filter((module) => module.owner === "@sheetwrite/core")
      .reduce((sum, module) => sum + module.rawBytes, 0),
    rootBarrelRawBytes: entry.modules
      .filter(
        (module) =>
          module.owner === "@sheetwrite/core" &&
          /(?:^|\/)(?:dist\/index\.js|src\/index\.ts)$/.test(module.id),
      )
      .reduce((sum, module) => sum + module.rawBytes, 0),
    eagerImports: entry.eagerImports,
  }));
  const retained_modules = pairs.map(({ owner, entry }) => {
    const modules = entry.modules.filter(
      (module) => module.owner === "@sheetwrite/core" && SYNC_ENTRY_MODULE_PATTERN.test(module.id),
    );
    return {
      bundler: owner.bundler as "next" | "vite",
      rawBytes: modules.reduce((sum, module) => sum + module.rawBytes, 0),
      brotliBytes: modules.reduce((sum, module) => sum + module.brotliBytes, 0),
    };
  });
  const leaked = retained_modules.find((measurement) => measurement.rawBytes > 0);
  if (leaked !== undefined) {
    throw new Error(
      `${leaked.bundler} ${COMPARABLE_ENTRY} retains ${leaked.rawBytes} B of @sheetwrite/core/sync modules`,
    );
  }
  return {
    comparison: {
      entry: COMPARABLE_ENTRY,
      buildMode: next.owner.provenance.buildMode,
      minified: true,
      externals: next.owner.provenance.externals,
      target: next.owner.provenance.target,
      sourceMaps: next.owner.provenance.sourceMaps,
      attributionMethod: next.owner.provenance.attributionMethod,
      minifiers: {
        next: next.owner.provenance.minifier,
        vite: vite.owner.provenance.minifier,
      },
      fixtureAndConfigurationDifferences: pairs.map(({ owner, entry }) => ({
        bundler: owner.bundler as "next" | "vite",
        eagerImports: entry.eagerImports,
        nonSheetwriteRawBytes: entry.modules
          .filter((module) => module.owner !== "@sheetwrite/core")
          .reduce((sum, module) => sum + module.rawBytes, 0),
        opaqueFrameworkRawBytes: entry.modules
          .filter((module) => module.attribution === "opaque-asset")
          .reduce((sum, module) => sum + module.rawBytes, 0),
      })),
    },
    firstPaint: first_paint,
    syncEntry: { modules: SYNC_ENTRY_MODULES, retainedModules: retained_modules },
  };
}

export async function loadBundlerEvidence(
  reuseBundlers: boolean,
  artifactDirectory?: string,
): Promise<BundlerEvidence[]> {
  if (!reuseBundlers) {
    const command = ["node", "test/bundler-fixtures/run.mjs"];
    if (artifactDirectory !== undefined) command.push("--artifacts", resolve(artifactDirectory));
    await runCommand(command);
  }
  const evidence: BundlerEvidence[] = [];
  for (const bundler of ["vite", "webpack", "next"] as const) {
    const path = join(bundlerEvidenceRoot, `${bundler}.json`);
    evidence.push(
      validateBundlerEvidence(
        await readJson<unknown>(path),
        `test-results/bundlers/${bundler}.json`,
      ),
    );
  }
  validateComparableAttribution(evidence);
  return evidence;
}

export function assertAttributionAssetsFresh(
  evidence: Pick<BundlerEvidence, "bundler" | "attribution">,
  assets: readonly Pick<AssetReport, "path" | "rawBytes" | "sha256">[],
): void {
  const asset_by_path = new Map(assets.map((asset) => [asset.path, asset]));
  for (const entry of evidence.attribution) {
    let generated_bytes = 0;
    for (const attributed of entry.assets) {
      const asset = asset_by_path.get(attributed.path);
      if (asset === undefined) {
        throw new Error(
          `${evidence.bundler} ${entry.name} attribution asset disappeared: ${attributed.path}`,
        );
      }
      if (asset.sha256 !== attributed.sha256) {
        throw new Error(
          `${evidence.bundler} ${entry.name} attribution asset SHA-256 changed: ${attributed.path}`,
        );
      }
      generated_bytes += asset.rawBytes;
    }
    if (generated_bytes !== entry.generatedBytes) {
      throw new Error(
        `${evidence.bundler} ${entry.name} generated bytes changed after attribution`,
      );
    }
  }
}
