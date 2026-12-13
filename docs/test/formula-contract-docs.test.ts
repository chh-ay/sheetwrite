import { describe, expect, it } from "bun:test";
import { join } from "node:path";

import {
  formulaFamilyNavigation,
  loadFormulaContractInventory,
  loadFormulaReferenceEntries,
  renderFormulaFunctionPages,
  syntaxLiterals,
} from "../../scripts/formula-docs.ts";
import { functionSlug } from "../../scripts/formula-function-pages.ts";
import { FORMULA_FAMILY_CARDS, UNSUPPORTED_FORMULA_GROUPS } from "../src/lib/formula-overview.ts";

const REPO_ROOT = join(import.meta.dir, "..", "..");

type FormulaInventory = {
  functions: Array<{ canonical: string; family: string }>;
  unsupportedCategories: Array<{ id: string; examples: string[] }>;
};

async function generated() {
  const inventory = (await loadFormulaContractInventory(REPO_ROOT)) as FormulaInventory;
  const pages = renderFormulaFunctionPages(inventory, await loadFormulaReferenceEntries(REPO_ROOT));
  const overview = pages.find((page) => page.route === "reference/formula-functions.md");
  if (overview === undefined) throw new Error("no overview page");
  const families = pages.filter((page) => page !== overview);
  return { inventory, overview, families };
}

describe("generated formula documentation contract", () => {
  it("publishes every function on exactly one family page, with every same-page link resolving", async () => {
    const { inventory, families, overview } = await generated();
    for (const formula of inventory.functions) {
      const holders = families.filter((page) =>
        page.table?.html.includes(
          `<span class="sw-code-function" data-pagefind-weight="10">${formula.canonical}</span>`,
        ),
      );
      expect(holders.map((page) => page.route)).toHaveLength(1);
    }
    for (const page of families) {
      // The table links its Excel differences, which the page lists.
      expect(page.content).toContain(`\n<FormulaReference family="${page.table?.family}">\n`);
      const ids = new Set([...page.content.matchAll(/ id="([^"]+)"/g)].map((match) => match[1]));
      for (const [, target] of `${page.content}${page.table?.html}`.matchAll(/ href="#([^"]+)"/g)) {
        expect(ids.has(target)).toBeTrue();
      }
    }
    expect(formulaFamilyNavigation([overview, ...families]).map((entry) => entry.href)).toEqual(
      families.map((page) => `/docs/${page.route.replace(/\.md$/, "/")}`),
    );
  });

  it("shows each function's syntax and purpose, and no internal contract", async () => {
    const { families } = await generated();
    for (const page of families) {
      const html = page.table?.html ?? "";
      expect(html).toContain("<th>Function and syntax</th><th>What it does</th></tr>");
      expect(html).not.toMatch(/Contract|Engine<\/th>|incumbent|required target|Default \+ full/u);
      expect(page.content).not.toMatch(/Signature:|Semantics:|Dialect:|Implementation:/u);
    }
  });

  it("keeps each argument of a syntax line together and marks the optional ones", async () => {
    const { families } = await generated();
    const math = families.find((page) => page.table?.family === "math")?.table?.html ?? "";
    expect(math).toContain(
      '<a href="/docs/reference/formula-functions/math/sum/"><span class="sw-code-function" data-pagefind-weight="10">SUM</span></a>(<span class="sw-formula-arg"><var>number1</var></span>, <span class="sw-formula-arg" data-optional>[<var>number2</var>]</span>, <span class="sw-formula-arg" data-optional>…</span>)',
    );
  });

  it("gives every family a card with its count, its common functions and a link to all of them", async () => {
    const { inventory, overview } = await generated();
    for (const [family, card] of Object.entries(FORMULA_FAMILY_CARDS)) {
      const members = inventory.functions.filter((formula) => formula.family === family);
      const href = `/docs/reference/formula-functions/${family}/`;
      expect(overview.content).toContain(
        `<p class="sw-function-family__count">${members.length} functions</p>`,
      );
      expect(overview.content).toContain(
        `<a class="sw-function-family__more" href="${href}">See all ${members.length}`,
      );
      for (const name of card.common) {
        expect(overview.content).toContain(`<a href="${href}${functionSlug(name)}/">${name}</a>`);
      }
    }
  });

  it("indexes every function from A to Z, each linking to the page its family table links", async () => {
    const { inventory, overview, families } = await generated();
    const index = overview.table?.html ?? "";
    expect(overview.table?.family).toBe("index");
    expect(overview.content).toContain('\n<FormulaReference family="index">\n');
    const links = [
      ...index.matchAll(/<li data-formula-name="[^"]*"><a href="([^"]+)">([^<]+)<\/a>/gu),
    ];
    expect(links.map((match) => match[2])).toEqual(
      inventory.functions
        .map((formula) => formula.canonical)
        .sort((left, right) => left.localeCompare(right)),
    );
    for (const [, href = "", name] of links) {
      const family_route = href.replace(/[^/]+\/$/u, "");
      const page = families.find(
        (entry) => `/docs/${entry.route.replace(/\.md$/, "/")}` === family_route,
      );
      expect(page?.table?.html).toContain(
        `<a href="${href}"><span class="sw-code-function" data-pagefind-weight="10">${name}</span></a>`,
      );
    }
  });

  it("lists unsupported functions in plain words, without internal ids or script paths", async () => {
    const { inventory, overview } = await generated();
    const section = overview.content.split("## Unsupported functions")[1] ?? "";
    expect(section).not.toMatch(/Evidence|scripts\/|\| Scope \||`volatile`|\(`[a-z-]+`\)/u);
    for (const category of inventory.unsupportedCategories) {
      const group = UNSUPPORTED_FORMULA_GROUPS[category.id];
      expect(group).toBeDefined();
      expect(section).toContain(`<p class="sw-unsupported__name">${group?.name}</p>`);
      expect(section).toContain(`The cell shows <code>${group?.shows}</code>`);
      expect(section).toContain(`href="${group?.see.href}">${group?.see.label}</a>`);
    }
  });

  it("accepts argument names and rejects example values in a syntax line", () => {
    expect(syntaxLiterals("range, criteria, [sum_range]")).toEqual([]);
    expect(syntaxLiterals("known_y's, [known_x's], [const]")).toEqual([]);
    expect(syntaxLiterals("probability, alpha, beta, [A], [B]")).toEqual([]);
    expect(syntaxLiterals("rows, cols, lambda(row, col)")).toEqual([]);
    expect(syntaxLiterals("number1, [number2], …")).toEqual([]);
    expect(syntaxLiterals("25, A1:A3, 0")).toEqual(["25", "A1:A3", "0"]);
    expect(syntaxLiterals('B2:B25, ">5"')).toEqual(["B2:B25", '">5"']);
    expect(syntaxLiterals("Where do you want to look?")).toEqual(["Where do you want to look?"]);
    expect(syntaxLiterals("array1, lambda_or_array<#>")).toEqual(["lambda_or_array<#>"]);
  });
});
