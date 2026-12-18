import { defineConfig } from "oxlint";

/**
 * Built-ins the ES2026 library types that some supported runtime lacks. The
 * supported runtimes are Chrome 140, Edge 140, Firefox 133, Safari 18.2 and
 * Node 25 (docs: Installation, Supported browsers). Each message names the
 * versions its built-in needs; remove the entry when the supported versions
 * reach them. The methods of an iterator itself, such as `.values().map()`,
 * need Safari 18.4 too, and no rule here can tell them from an array's.
 */
const NEWER_THAN_SUPPORTED_RUNTIMES = [
  {
    property: "getOrInsert",
    message:
      "Not on every supported runtime: needs Chrome 145, Firefox 144, Safari 26.2 and Node 26.",
  },
  {
    property: "getOrInsertComputed",
    message:
      "Not on every supported runtime: needs Chrome 145, Firefox 144, Safari 26.2 and Node 26.",
  },
  {
    object: "Math",
    property: "sumPrecise",
    message:
      "Not on every supported runtime: needs Chrome 147, Firefox 137 and Safari 26.2; no Node release has it.",
  },
  {
    object: "Iterator",
    property: "concat",
    message:
      "Not on every supported runtime: needs Chrome 146, Firefox 147, Safari 26.4 and Node 26.",
  },
  {
    object: "Iterator",
    property: "from",
    message: "Not on every supported runtime: iterator helpers need Safari 18.4.",
  },
  {
    object: "Error",
    property: "isError",
    message:
      "Not on every supported runtime: needs Firefox 138 and Safari 18.4 on iOS; no Safari release on macOS has it.",
  },
  {
    object: "JSON",
    property: "rawJSON",
    message: "Not on every supported runtime: needs Firefox 135 and Safari 18.4.",
  },
  {
    object: "JSON",
    property: "isRawJSON",
    message: "Not on every supported runtime: needs Firefox 135 and Safari 18.4.",
  },
  {
    object: "Promise",
    property: "try",
    message: "Not on every supported runtime: needs Firefox 134.",
  },
  {
    object: "RegExp",
    property: "escape",
    message: "Not on every supported runtime: needs Firefox 134.",
  },
];

export default defineConfig({
  plugins: ["typescript", "unicorn", "oxc", "react", "jsx-a11y"],
  categories: {
    correctness: "error",
  },
  rules: {
    "typescript/no-explicit-any": "warn",
    "no-unused-vars": [
      "error",
      {
        ignoreRestSiblings: true,
        argsIgnorePattern: "^_",
        varsIgnorePattern: "^_",
        caughtErrorsIgnorePattern: "^_",
      },
    ],
    "unicorn/no-new-array": "off",
    "unicorn/no-useless-spread": "off",
    "unicorn/no-useless-fallback-in-spread": "off",
    "jsx-a11y/prefer-tag-over-role": "off",
    "react/refs": "off",
    "react/set-state-in-effect": "off",
    "react/purity": "off",
    "react/globals": "off",
    "react/immutability": "off",
    "react/preserve-manual-memoization": "off",
    "react/static-components": "off",
  },
  overrides: [
    {
      files: ["**/test/**", "**/*.test.ts"],
      rules: {
        "typescript/no-this-alias": "off",
      },
    },
    {
      files: ["packages/*/src/**"],
      rules: {
        "no-restricted-properties": ["error", ...NEWER_THAN_SUPPORTED_RUNTIMES],
      },
    },
    {
      // The XLSX codec takes its values from core's light subpaths. A value
      // from the root entry loads the whole grid into every process that
      // converts a file, which a server that only converts files pays at start.
      files: ["packages/xlsx/src/**"],
      rules: {
        "no-restricted-imports": [
          "error",
          {
            paths: [
              {
                name: "@sheetwrite/core",
                allowTypeImports: true,
                message:
                  "Import values from @sheetwrite/core/codec (re-export them there); the root entry loads the whole grid.",
              },
            ],
          },
        ],
      },
    },
    {
      // Core also builds its DOM with h() and s(). An override replaces the
      // rule's list, so this one holds the shared entries too. dom.ts is where
      // h() and s() create elements. canvas-paint.ts and cell-fill-paint.ts
      // run in the render worker too, where a document canvas is only the
      // fallback without OffscreenCanvas, so they stay free of the DOM helpers.
      files: ["packages/core/src/**"],
      excludeFiles: [
        "packages/core/src/dom.ts",
        "packages/core/src/canvas-paint.ts",
        "packages/core/src/cell-fill-paint.ts",
      ],
      rules: {
        "no-restricted-properties": [
          "error",
          {
            object: "document",
            property: "createElement",
            message: "Build HTML with h() from dom.ts (CONTRIBUTING.md, Building UI).",
          },
          {
            object: "document",
            property: "createElementNS",
            message: "Build SVG with s() from dom.ts (CONTRIBUTING.md, Building UI).",
          },
          ...NEWER_THAN_SUPPORTED_RUNTIMES,
        ],
      },
    },
  ],
  ignorePatterns: [
    ".agents",
    "**/dist",
    "**/pkg",
    "**/*.d.ts",
    "bench/results",
    "docs/src/generated",
    "docs/src/routeTree.gen.ts",
  ],
});
