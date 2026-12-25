import { CONTENT_COMPONENTS } from "./content-components.ts";

interface TextNode {
  type: string;
  tagName?: string;
  value?: string;
  children?: TextNode[];
  position?: { start: { line: number } };
}

/** A line that opens or closes a fence, or a component's tag: `<Card`, `</Steps>`. */
const MARKUP = new RegExp(
  `^\\s*(?:\`\`\`|~~~).*|</?(?:${Object.keys(CONTENT_COMPONENTS).join("|")})\\b`,
  "m",
);

/**
 * Rehype plugin: a page that would show its own markup as text fails the
 * build. A fence whose opening line Markdown rejects, for example because it
 * holds a backtick, is a paragraph, and its closing line then turns the rest
 * of the page into code.
 */
export function refuseMarkupAsText() {
  return (tree: TextNode, file: { readonly path: string }): void => {
    const visit = (node: TextNode): void => {
      if (node.tagName === "code" || node.tagName === "pre") return;
      const markup = node.type === "text" ? MARKUP.exec(node.value ?? "")?.[0].trim() : undefined;
      if (markup !== undefined) {
        const line = node.position?.start.line;
        throw new Error(
          `${file.path}${line === undefined ? "" : `:${line}`} shows its markup as text: ${markup}`,
        );
      }
      node.children?.forEach(visit);
    };
    visit(tree);
  };
}
