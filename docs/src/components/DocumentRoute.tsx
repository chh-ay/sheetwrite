import { breadcrumbsFor } from "@docs/lib/navigation.js";
import {
  cardHref,
  documentStructuredData,
  markdownTwinPath,
  pageImageMeta,
  pageMeta,
  pageTitle,
} from "@docs/lib/seo.js";
import { NoHydration } from "solid-js/web";

import { pageHasArt } from "../art/docs-pictures.js";
import { FormulaReference, PackageCommand } from "../islands/content.js";
import {
  type DocumentComponents,
  type DocumentRecord,
  loadedDocumentComponent,
} from "../lib/content.js";
import { DocsShell } from "./DocsShell.js";
import PerfFigure from "./PerfFigure.js";

import artStylesheet from "../art/art.css?url";

/*
 * A documentation page, for the docs routes (routes/docs.$.tsx and the
 * overview, routes/docs.index.tsx): its head and its static body.
 */

/** Build-inserted components; the interactive ones are islands. */
const DOCUMENT_COMPONENTS: DocumentComponents = { FormulaReference, PackageCommand, PerfFigure };

export type DocumentMetadata = DocumentRecord & { readonly href: string };

export function documentHead(metadata: DocumentMetadata) {
  const { title, headTitle: head_title, description, href } = metadata;
  const trail = breadcrumbsFor(href, title);
  // A shared card shows its group's page, which the trail names.
  const card = cardHref(href);
  const card_alt =
    card === href ? title : (trail.find((crumb) => crumb.href === card)?.label ?? title);
  return {
    meta: [
      ...pageMeta(pageTitle(head_title), description),
      { property: "og:type", content: "article" },
      ...pageImageMeta(href, card_alt),
    ],
    // A page whose header or body shows art links its stylesheet once.
    links: [
      ...[...new Set([...metadata.stylesheets, ...(pageHasArt(href) ? [artStylesheet] : [])])].map(
        (stylesheet) => ({ rel: "stylesheet", href: stylesheet }),
      ),
      // The page's Markdown copy, for an agent that wants its text without the HTML.
      { rel: "alternate", type: "text/markdown", href: markdownTwinPath(href) },
    ],
    scripts: [
      {
        type: "application/ld+json",
        children: documentStructuredData({
          title,
          description,
          href,
          trail,
        }),
      },
    ],
  };
}

/** A static page: only its islands carry hydration keys (islands/Island.tsx). */
export function DocumentRoute(props: { readonly metadata: DocumentMetadata }) {
  const metadata = props.metadata;
  // The loaders keyed the loaded module by splat: the address below /docs/.
  const Content = loadedDocumentComponent(metadata.href.replace(/^\/docs\//, ""));
  if (Content === undefined) throw new Error(`${metadata.href} has no loaded module`);
  return (
    <NoHydration>
      <DocsShell
        activeHref={metadata.href}
        api={metadata.api}
        description={metadata.description}
        kind={metadata.kind}
        outline={metadata.outline}
        reserveOutline
        sourcePath={metadata.sourcePath}
        symbolCount={metadata.symbols}
        title={metadata.title}
      >
        <Content components={DOCUMENT_COMPONENTS} />
      </DocsShell>
    </NoHydration>
  );
}
