import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";

interface MarkdownNode {
  type: string;
  meta?: string | null;
  value?: string;
  children?: MarkdownNode[];
}

/** The compiler's own note on the first line, which no reader needs. */
const COMPILER_NOTE = /^\/\*\* @jsx[^\n]*\n/;

/** A fence with `file="./App.tsx"` shows that file, beside its document, so the code a page runs stands once. */
export function fileFences() {
  return (tree: MarkdownNode, document: { path?: string }): void => {
    const visit = (node: MarkdownNode): void => {
      const file = /\bfile="([^"]+)"\s*/.exec(node.type === "code" ? (node.meta ?? "") : "");
      if (file?.[1] !== undefined && document.path !== undefined) {
        const source = readFileSync(join(dirname(document.path), file[1]), "utf8");
        node.value = source.replace(COMPILER_NOTE, "").trimEnd();
        node.meta = node.meta?.replace(file[0], "");
      }
      for (const child of node.children ?? []) visit(child);
    };
    visit(tree);
  };
}
