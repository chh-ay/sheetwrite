// Puts the pictures into compiled pages: one on each section card that has one,
// and one after each heading the placement table names
// (art/docs-pictures.ts). Runs after rehype-slug, so headings have their ids.
// A placement whose heading is missing fails the build, so the table can't
// drift from the pages.
import { AFTER_LEAD, AT_START, DOCS_PICTURE_PLACEMENTS } from "../art/docs-pictures.js";
import { CARD_PICTURE_TAG, FIGURES_STYLESHEET, framedShot } from "./content-components.js";

interface HastNode {
  type: string;
  tagName?: string;
  name?: string;
  value?: string;
  properties?: Record<string, unknown>;
  attributes?: { type: string; name: string; value: string }[];
  children?: HastNode[];
  data?: unknown;
}

/** Content files sit under docs/src/content/docs/; a file path holds this once. */
const CONTENT_ROOT = "/src/content/docs/";
const PICTURE_MODULE = new URL("../cell/CellPicture.tsx", import.meta.url).pathname;
const ART_STYLESHEET = new URL("../art/art.css", import.meta.url).pathname;

/** The docs address of a content file: `start/index.md` is `/docs/start/`. */
function page_address(path: string): string | undefined {
  const index = path.indexOf(CONTENT_ROOT);
  if (index < 0) return undefined;
  const page = path
    .slice(index + CONTENT_ROOT.length)
    .replace(/\.(?:md|mdx)$/, "")
    .replace(/(?:^|\/)index$/, "");
  return page.length === 0 ? "/docs/" : `/docs/${page}/`;
}

function picture(attributes: Record<string, string>, flow: boolean): HastNode {
  return {
    type: flow ? "mdxJsxFlowElement" : "mdxJsxTextElement",
    name: "CellPicture",
    attributes: Object.entries(attributes).map(([name, value]) => ({
      type: "mdxJsxAttribute",
      name,
      value,
    })),
    children: [],
  };
}

/** Puts in the cards' pictures; returns whether there are any. */
function place_card_pictures(node: HastNode): boolean {
  let changed = false;
  node.children = node.children?.map((child) => {
    if (child.tagName === CARD_PICTURE_TAG) {
      changed = true;
      return picture({ name: String(child.properties?.dataName), place: "card" }, false);
    }
    if (place_card_pictures(child)) changed = true;
    return child;
  });
  return changed;
}

/** What a page's placements put in: drawn pictures, screenshots, or both. */
interface Placed {
  readonly pictures: boolean;
  readonly shots: boolean;
}

/** Where a placement goes in the body's children: the index to insert at, or -1 when its anchor is missing. */
function insertion_index(children: readonly HastNode[], after: string): number {
  if (after === AT_START) return children.findIndex((child) => child.type === "element");
  const anchor =
    after === AFTER_LEAD
      ? children.findIndex((child) => child.tagName === "p")
      : children.findIndex(
          (child) => /^h[2-4]$/.test(child.tagName ?? "") && child.properties?.id === after,
        );
  return anchor < 0 ? -1 : anchor + 1;
}

/** Inserts each placed picture or screenshot at the top, after its heading, or after the lead paragraph. */
function place_pictures(tree: HastNode, address: string): Placed {
  const placements = DOCS_PICTURE_PLACEMENTS[address] ?? [];
  const children = tree.children ?? [];
  for (const placement of placements) {
    const { after } = placement;
    const index = insertion_index(children, after);
    const what =
      "picture" in placement ? `${placement.picture} picture` : `${placement.shot.name} screenshot`;
    if (index < 0) {
      const anchor =
        after === AT_START ? "body" : after === AFTER_LEAD ? "lead paragraph" : `heading #${after}`;
      throw new Error(`${address}: no ${anchor} for the ${what}`);
    }
    const node =
      "picture" in placement
        ? picture({ name: placement.picture }, true)
        : framedShot(placement.shot);
    children.splice(index, 0, node);
  }
  tree.children = children;
  return {
    pictures: placements.some((placement) => "picture" in placement),
    shots: placements.some((placement) => "shot" in placement),
  };
}

function esm(body: unknown[]): HastNode {
  return {
    type: "mdxjsEsm",
    value: "",
    data: { estree: { type: "Program", sourceType: "module", body } },
  };
}

const literal = (value: string) => ({ type: "Literal", value, raw: JSON.stringify(value) });

/** `import <name> from "<sheet>?url"`, as an import declaration. */
function stylesheet_import(name: string, sheet: string) {
  return {
    type: "ImportDeclaration",
    specifiers: [{ type: "ImportDefaultSpecifier", local: { type: "Identifier", name } }],
    source: literal(`${sheet}?url`),
  };
}

/**
 * Imports CellPicture and the art stylesheet when the page draws art, and the
 * figures stylesheet when it places screenshots, and adds those stylesheets to
 * the page's `stylesheets` export.
 */
function link_pictures(
  tree: HastNode,
  { art, shots }: Readonly<{ art: boolean; shots: boolean }>,
): void {
  const declarations: unknown[] = [];
  const sheets: { type: string; name: string }[] = [];
  if (art) {
    declarations.push(
      {
        type: "ImportDeclaration",
        specifiers: [
          { type: "ImportDefaultSpecifier", local: { type: "Identifier", name: "CellPicture" } },
        ],
        source: literal(PICTURE_MODULE),
      },
      stylesheet_import("artStylesheet", ART_STYLESHEET),
    );
    sheets.push({ type: "Identifier", name: "artStylesheet" });
  }
  if (shots) {
    declarations.push(stylesheet_import("shotStylesheet", FIGURES_STYLESHEET));
    sheets.push({ type: "Identifier", name: "shotStylesheet" });
  }
  const imports = esm(declarations);
  const children = tree.children ?? [];
  type Program = {
    body: {
      type: string;
      declaration?: { declarations?: { id: { name: string }; init: { elements: unknown[] } }[] };
    }[];
  };
  const exported = children
    .filter((child) => child.type === "mdxjsEsm")
    .flatMap((child) => (child.data as { estree: Program }).estree.body)
    .flatMap((statement) =>
      statement.type === "ExportNamedDeclaration"
        ? (statement.declaration?.declarations ?? [])
        : [],
    )
    .find((declaration) => declaration.id.name === "stylesheets");
  if (exported !== undefined) {
    exported.init.elements.push(...sheets);
    tree.children = [imports, ...children];
    return;
  }
  const export_sheets = esm([
    {
      type: "ExportNamedDeclaration",
      specifiers: [],
      source: null,
      declaration: {
        type: "VariableDeclaration",
        kind: "const",
        declarations: [
          {
            type: "VariableDeclarator",
            id: { type: "Identifier", name: "stylesheets" },
            init: { type: "ArrayExpression", elements: sheets },
          },
        ],
      },
    },
  ]);
  tree.children = [imports, export_sheets, ...children];
}

/** The rehype plugin: art and screenshots in the docs pages that have them. */
export function rehypeDocsPictures() {
  return (tree: HastNode, file: { path?: string }): void => {
    const address = page_address(file.path ?? "");
    if (address === undefined) return;
    const replaced = place_card_pictures(tree);
    const placed = place_pictures(tree, address);
    if (replaced || placed.pictures || placed.shots)
      link_pictures(tree, { art: replaced || placed.pictures, shots: placed.shots });
  };
}
