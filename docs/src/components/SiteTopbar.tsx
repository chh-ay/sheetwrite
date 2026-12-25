import type { DocsTabId } from "@docs/lib/navigation.js";

import { SiteFrame } from "./SiteFrame.js";

/** The part of the site a page outside the documentation belongs to. */
function part_of(pathname: string): DocsTabId | "home" | undefined {
  if (pathname === "/") return "home";
  return pathname.startsWith("/showcases/") ? "showcases" : undefined;
}

/** The frame of a page outside the documentation: home, the showcases and the 404 page. */
export function SiteTopbar(props: { readonly pathname: string }) {
  return <SiteFrame activeHref={props.pathname} section={part_of(props.pathname)} />;
}
